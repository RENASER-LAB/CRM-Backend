//! Materiales y transcripciones en PostgreSQL: el registro de un video con su huella (041-R4) y las palabras de su
//! transcripción, guardadas una sola vez (041-R6). Implementa [`Materiales`] y [`Transcripciones`]; los usan registrar material
//! y el procesador. Cada operación corre en la transacción de su empresa.

use crate::auditoria::{ENTIDAD_MATERIAL, anotar};
use crate::filas::FilaMaterial;
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::PgPool;
use studios_application::ports::outbound::{DatosAuditoria, Materiales, Registrado, Transcripciones};
use studios_domain::{Material, Palabra};
use uuid::Uuid;

/// Inserta el material; la misma huella en la empresa no inserta nada.
const SQL_REGISTRAR: &str = "INSERT INTO studios.materiales
    (id, empresa_id, marca_id, ruta, huella, duracion_ms, con_permiso_uso, permiso_vence_en, registrado_por)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
    ON CONFLICT (empresa_id, huella) DO NOTHING RETURNING id";
const SQL_POR_HUELLA: &str =
    "SELECT id, marca_id FROM studios.materiales WHERE empresa_id = $1 AND huella = $2";
const SQL_POR_IDS: &str =
    "SELECT id, empresa_id, marca_id, ruta, huella, duracion_ms, con_permiso_uso, permiso_vence_en,
        registrado_por FROM studios.materiales WHERE empresa_id = $1 AND id = ANY($2)";
const SQL_PALABRAS: &str =
    "SELECT palabras::text FROM studios.transcripciones WHERE empresa_id = $1 AND material_id = $2";
const SQL_GUARDAR_PALABRAS: &str = "INSERT INTO studios.transcripciones (empresa_id, material_id, palabras)
    VALUES ($1, $2, $3::text::jsonb) ON CONFLICT (empresa_id, material_id) DO NOTHING";

/// Materiales y transcripciones en PostgreSQL.
#[derive(Clone)]
pub struct MaterialesPg {
    pool: PgPool,
}

impl MaterialesPg {
    /// Usa el pool de `crm_app` que arma `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Un intento de registrar en su propia transacción; `None` si la fila con esa huella que chocó ya no está (se deshizo).
    async fn intentar_registrar(
        &self,
        m: &Material,
        auditoria: &DatosAuditoria,
    ) -> Result<Option<Registrado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, m.empresa()).await?;
        let creado: Option<Uuid> = sqlx::query_scalar(SQL_REGISTRAR)
            .bind(m.id())
            .bind(m.empresa().valor())
            .bind(m.marca().valor())
            .bind(m.ruta().como_texto())
            .bind(m.huella())
            .bind(
                i32::try_from(m.duracion_ms())
                    .map_err(|_| ErrorAlmacen::Interno("duración fuera de rango".into()))?,
            )
            .bind(m.con_permiso_uso())
            .bind(m.permiso_vence_en())
            .bind(m.registrado_por())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let resultado = match creado {
            Some(id) => {
                let cambios = json!({"despues": {"marca": m.marca().valor(), "huella": m.huella()}});
                anotar(&mut tx, m.empresa(), auditoria, ENTIDAD_MATERIAL, id, cambios).await?;
                Registrado::Nuevo
            }
            None => {
                let existente: Option<(Uuid, Uuid)> = sqlx::query_as(SQL_POR_HUELLA)
                    .bind(m.empresa().valor())
                    .bind(m.huella())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(error_almacen)?;
                match existente {
                    None => return Ok(None),
                    Some((id, marca)) if marca == m.marca().valor() => Registrado::YaExistia(id),
                    Some(_) => Registrado::EnOtraMarca,
                }
            }
        };
        tx.commit().await.map_err(error_almacen)?;
        Ok(Some(resultado))
    }
}

impl Materiales for MaterialesPg {
    /// Inserta con `SQL_REGISTRAR` y audita. Si la huella ya estaba: de la misma marca devuelve su id (`YaExistia`); de OTRA marca
    /// no devuelve nada suyo (`EnOtraMarca`: ni el id ni que existe). Si la fila que chocó se deshizo antes de leerla, reintenta
    /// (hasta 3 veces) en vez de fallar.
    async fn registrar(&self, m: &Material, auditoria: &DatosAuditoria) -> Result<Registrado, ErrorAlmacen> {
        for _ in 0..3 {
            if let Some(r) = self.intentar_registrar(m, auditoria).await? {
                return Ok(r);
            }
        }
        Err(ErrorAlmacen::NoDisponible)
    }

    /// Lee los materiales pedidos con `SQL_POR_IDS`; los de otra empresa no aparecen (seguridad por fila).
    async fn por_ids(&self, empresa: EmpresaId, ids: &[Uuid]) -> Result<Vec<Material>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaMaterial> = sqlx::query_as(SQL_POR_IDS)
            .bind(empresa.valor())
            .bind(ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaMaterial::a_material).collect()
    }
}

/// Las palabras como JSON `[{"t":…,"i":…,"f":…}]` para guardarlas.
fn palabras_a_json(palabras: &[Palabra]) -> Value {
    Value::Array(
        palabras
            .iter()
            .map(|p| json!({"t": p.texto, "i": p.inicio_ms, "f": p.fin_ms}))
            .collect(),
    )
}

/// Las palabras desde el JSON guardado; un elemento roto es un error del almacén.
fn palabras_de_json(texto: &str) -> Result<Vec<Palabra>, ErrorAlmacen> {
    let roto = || ErrorAlmacen::Interno("transcripción con un dato roto".into());
    let valor: Value = serde_json::from_str(texto).map_err(|_| roto())?;
    valor
        .as_array()
        .ok_or_else(roto)?
        .iter()
        .map(|p| {
            let n = |k: &str| {
                p.get(k)
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
            };
            Ok(Palabra {
                texto: p.get("t").and_then(Value::as_str).ok_or_else(roto)?.to_owned(),
                inicio_ms: n("i").ok_or_else(roto)?,
                fin_ms: n("f").ok_or_else(roto)?,
            })
        })
        .collect()
}

impl Transcripciones for MaterialesPg {
    /// Las palabras guardadas del material, o `None` si nunca se transcribió.
    async fn de_material(
        &self,
        empresa: EmpresaId,
        material: Uuid,
    ) -> Result<Option<Vec<Palabra>>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let texto: Option<String> = sqlx::query_scalar(SQL_PALABRAS)
            .bind(empresa.valor())
            .bind(material)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        texto.as_deref().map(palabras_de_json).transpose()
    }

    /// Guarda las palabras una sola vez: si ya había transcripción, `ON CONFLICT DO NOTHING` la deja como estaba.
    async fn guardar(
        &self,
        empresa: EmpresaId,
        material: Uuid,
        palabras: &[Palabra],
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_GUARDAR_PALABRAS)
            .bind(empresa.valor())
            .bind(material)
            .bind(palabras_a_json(palabras).to_string())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}
