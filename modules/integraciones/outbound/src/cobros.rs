//! Los datos con que cobra una marca sin pasarela, con la empresa fijada (seguridad por fila).

use integraciones_api::{CobroGuardado, LeerCobroGuardado};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

/// Los cobros directos de una empresa en PostgreSQL.
#[derive(Clone)]
pub struct CobrosPg {
    pool: PgPool,
}

impl CobrosPg {
    /// Arma el adaptador sobre el pool de `crm_app`; lo crea `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LeerCobroGuardado for CobrosPg {
    /// La fila activa de la marca antes que la de la empresa, en una sola consulta.
    async fn cobro_de(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
    ) -> Result<Option<CobroGuardado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        // `datos` sale como texto: el feature `json` de SQLx no está aprobado.
        let fila: Option<(String, Vec<String>)> = sqlx::query_as(
            "SELECT datos::text, medios FROM integraciones.integraciones
             WHERE empresa_id = $1 AND proveedor = 'cobro_directo' AND estado = 'activa'
               AND (marca_id = $2 OR marca_id IS NULL)
             ORDER BY marca_id NULLS LAST LIMIT 1",
        )
        .bind(empresa.valor())
        .bind(marca.map(MarcaId::valor))
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        fila.map(|(datos, medios)| {
            Ok(CobroGuardado {
                datos: leer_json(&datos)?,
                medios,
            })
        })
        .transpose()
    }
}

/// El JSON guardado; que no se pueda leer es una falla nuestra.
fn leer_json(texto: &str) -> Result<Value, ErrorAlmacen> {
    serde_json::from_str(texto).map_err(|e| ErrorAlmacen::Interno(format!("datos de cobro ilegibles: {e}")))
}

/// La fila de cobro de una marca, o la de toda la empresa, con su versión.
#[derive(Debug, Clone, PartialEq)]
pub struct FilaDeCobro {
    pub id: Uuid,
    pub cobro: CobroGuardado,
    /// Una huella de lo guardado: cambia con cada edición. Sirve para que dos personas no se pisen; no es un secreto.
    pub version: String,
}

/// Por qué no se guardó un cobro.
#[derive(Debug)]
pub enum ErrorDeCobro {
    /// Lo guardado ya no es la versión que se vio.
    CambioAjeno,
    /// La marca no es de la empresa.
    MarcaAjena,
    Almacen(ErrorAlmacen),
}

impl From<ErrorAlmacen> for ErrorDeCobro {
    fn from(e: ErrorAlmacen) -> Self {
        Self::Almacen(e)
    }
}

/// Lee la fila justo de esa marca (o de la empresa) y la bloquea hasta que termine la transacción de `conexion`, ya fijada a la empresa.
pub async fn bloquear_cobro_en(
    conexion: &mut PgConnection,
    empresa: EmpresaId,
    marca: Option<MarcaId>,
) -> Result<Option<FilaDeCobro>, ErrorAlmacen> {
    let fila: Option<(Uuid, String, Vec<String>, String)> = sqlx::query_as(
        "SELECT id, datos::text, medios, md5(datos::text || medios::text) FROM integraciones.integraciones
         WHERE empresa_id = $1 AND proveedor = 'cobro_directo' AND marca_id IS NOT DISTINCT FROM $2 FOR UPDATE",
    )
    .bind(empresa.valor())
    .bind(marca.map(MarcaId::valor))
    .fetch_optional(conexion)
    .await
    .map_err(error_almacen)?;
    fila.map(|(id, datos, medios, version)| {
        let datos = leer_json(&datos)?;
        Ok(FilaDeCobro {
            id,
            cobro: CobroGuardado { datos, medios },
            version,
        })
    })
    .transpose()
}

/// Guarda el cobro en la transacción de `conexion` si lo guardado sigue en la `vista` que se vio; devuelve la fila de antes, el id y la
/// versión nueva. No confirma ni audita: lo hace quien abrió la transacción (`apps/api`, con ventas). `conectada_por` es la membresía
/// de quien lo configura la primera vez.
pub async fn guardar_cobro_en(
    conexion: &mut PgConnection,
    empresa: EmpresaId,
    marca: Option<MarcaId>,
    nuevo: &CobroGuardado,
    vista: Option<&str>,
    conectada_por: Uuid,
) -> Result<(Option<FilaDeCobro>, Uuid, String), ErrorDeCobro> {
    let antes = bloquear_cobro_en(conexion, empresa, marca).await?;
    if antes.as_ref().map(|f| f.version.as_str()) != vista {
        return Err(ErrorDeCobro::CambioAjeno);
    }
    let datos = nuevo.datos.to_string();
    let consulta = match &antes {
        Some(f) => sqlx::query_as(
            "UPDATE integraciones.integraciones SET datos = $3::jsonb, medios = $4 WHERE empresa_id = $1 AND id = $2
             RETURNING id, md5(datos::text || medios::text)",
        )
        .bind(empresa.valor())
        .bind(f.id)
        .bind(datos)
        .bind(&nuevo.medios),
        None => sqlx::query_as(
            "INSERT INTO integraciones.integraciones
               (empresa_id, proveedor, id_externo, marca_id, datos, medios, conectada_por, estado, conectada_en)
             VALUES ($1, 'cobro_directo', COALESCE($2::text, 'empresa'), $2, $3::jsonb, $4, $5, 'activa', now())
             RETURNING id, md5(datos::text || medios::text)",
        )
        .bind(empresa.valor())
        .bind(marca.map(MarcaId::valor))
        .bind(datos)
        .bind(&nuevo.medios)
        .bind(conectada_por),
    };
    let (id, version): (Uuid, String) = consulta.fetch_one(conexion).await.map_err(|e| {
        if viola_unica(&e, "integraciones_externa_unica") {
            ErrorDeCobro::CambioAjeno
        } else if viola_foranea(&e, "integraciones_marca") {
            ErrorDeCobro::MarcaAjena
        } else {
            ErrorDeCobro::Almacen(error_almacen(e))
        }
    })?;
    Ok((antes, id, version))
}
