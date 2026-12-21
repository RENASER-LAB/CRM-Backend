//! El historial de planes y controles de una producción (`studios.produccion_planes`): una fila por plan y por control, con
//! número creciente. Implementa [`Planes`]; lo usa el procesador para guardar cada intento y retomar tras un reinicio.

use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool};
use studios_application::ports::outbound::{PlanGuardado, Planes};
use studios_domain::Corte;
use uuid::Uuid;

/// Bloquea la producción para que dos escrituras no calculen el mismo número.
const SQL_BLOQUEO: &str =
    "SELECT 1 FROM studios.producciones WHERE empresa_id = $1 AND id = $2 FOR NO KEY UPDATE";
/// Inserta la fila con el número siguiente de la producción.
const SQL_GUARDAR: &str = "INSERT INTO studios.produccion_planes
    (empresa_id, produccion_id, numero, titulo, cortes, con_subtitulos, resultado, problemas)
    SELECT $1::uuid, $2::uuid, (coalesce(max(numero), 0) + 1)::smallint, $3::text, $4::text::jsonb, $5::boolean, $6::text,
           $7::text::jsonb
    FROM studios.produccion_planes WHERE empresa_id = $1 AND produccion_id = $2
    RETURNING numero";
const SQL_ULTIMO: &str =
    "SELECT numero, titulo, cortes::text AS cortes, con_subtitulos, resultado, problemas::text AS problemas
    FROM studios.produccion_planes WHERE empresa_id = $1 AND produccion_id = $2 AND resultado = 'plan_aprobado'
    ORDER BY numero DESC LIMIT 1";

/// Planes en PostgreSQL.
#[derive(Clone)]
pub struct PlanesPg {
    pool: PgPool,
}

impl PlanesPg {
    /// Usa el pool de `crm_app` que arma `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Una fila de `produccion_planes`.
#[derive(FromRow)]
struct FilaPlan {
    numero: i16,
    titulo: String,
    cortes: String,
    con_subtitulos: bool,
    resultado: String,
    problemas: String,
}

/// Los cortes como JSON para guardarlos.
fn cortes_a_json(cortes: &[Corte]) -> Value {
    Value::Array(
        cortes
            .iter()
            .map(|c| json!({"material": c.material, "inicio_ms": c.inicio_ms, "fin_ms": c.fin_ms, "gancho": c.es_gancho}))
            .collect(),
    )
}

/// Los cortes desde el JSON guardado; un elemento roto es un error del almacén.
fn cortes_de_json(texto: &str) -> Result<Vec<Corte>, ErrorAlmacen> {
    let roto = || ErrorAlmacen::Interno("plan con un dato roto".into());
    let valor: Value = serde_json::from_str(texto).map_err(|_| roto())?;
    valor
        .as_array()
        .ok_or_else(roto)?
        .iter()
        .map(|c| {
            let n = |k: &str| {
                c.get(k)
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
            };
            Ok(Corte {
                material: c
                    .get("material")
                    .and_then(Value::as_str)
                    .and_then(|s| Uuid::parse_str(s).ok())
                    .ok_or_else(roto)?,
                inicio_ms: n("inicio_ms").ok_or_else(roto)?,
                fin_ms: n("fin_ms").ok_or_else(roto)?,
                es_gancho: c.get("gancho").and_then(Value::as_bool).ok_or_else(roto)?,
            })
        })
        .collect()
}

/// El resultado guardado como el texto fijo que usa el puerto.
fn resultado_fijo(texto: &str) -> Result<&'static str, ErrorAlmacen> {
    ["plan_invalido", "plan_aprobado", "control_fallido", "control_ok"]
        .into_iter()
        .find(|r| *r == texto)
        .ok_or_else(|| ErrorAlmacen::Interno("plan con un resultado roto".into()))
}

impl Planes for PlanesPg {
    /// Bloquea la producción, calcula el número siguiente dentro del `INSERT` y lo devuelve.
    async fn guardar(
        &self,
        empresa: EmpresaId,
        produccion: Uuid,
        plan: &PlanGuardado,
    ) -> Result<u16, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(SQL_BLOQUEO)
            .bind(empresa.valor())
            .bind(produccion)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let numero: i16 = sqlx::query_scalar(SQL_GUARDAR)
            .bind(empresa.valor())
            .bind(produccion)
            .bind(&plan.titulo)
            .bind(cortes_a_json(&plan.cortes).to_string())
            .bind(plan.con_subtitulos)
            .bind(plan.resultado)
            .bind(json!(plan.problemas).to_string())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        u16::try_from(numero).map_err(|_| ErrorAlmacen::Interno("número de plan fuera de rango".into()))
    }

    /// El último plan APROBADO (resultado `plan_aprobado`) con su número, sus cortes y sus problemas.
    async fn ultimo(
        &self,
        empresa: EmpresaId,
        produccion: Uuid,
    ) -> Result<Option<(u16, PlanGuardado)>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaPlan> = sqlx::query_as(SQL_ULTIMO)
            .bind(empresa.valor())
            .bind(produccion)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let roto = || ErrorAlmacen::Interno("plan con un dato roto".into());
        fila.map(|f| {
            let problemas: Vec<String> = serde_json::from_str(&f.problemas).map_err(|_| roto())?;
            Ok((
                u16::try_from(f.numero).map_err(|_| roto())?,
                PlanGuardado {
                    titulo: f.titulo,
                    cortes: cortes_de_json(&f.cortes)?,
                    con_subtitulos: f.con_subtitulos,
                    resultado: resultado_fijo(&f.resultado)?,
                    problemas,
                },
            ))
        })
        .transpose()
    }
}
