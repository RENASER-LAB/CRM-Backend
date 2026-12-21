//! Cola de entrada global. Cada consulta de usuario o de campaña filtra explícitamente por empresa.

use conversaciones_api::{Plataforma, UbicarCanal};
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use kernel::{EmpresaId, ErrorAlmacen, Limite};
use plataforma::bd::error_almacen;
use sqlx::{FromRow, PgPool};
use std::sync::Arc;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use webhooks_api::{Aviso, ReprocesarAvisos};
use webhooks_application::{
    AvisoConError, Canales, ColaDeAvisos, Empresas, Recibido, RecibirAvisos, ReservaAviso,
};

pub struct CanalesPorApi<C>(pub C);
impl<C: UbicarCanal> Canales for CanalesPorApi<C> {
    /// La página de un formulario de Meta se resuelve en la red Facebook.
    async fn empresa(&self, pagina: &str) -> Result<Option<EmpresaId>, ErrorAlmacen> {
        Ok(self
            .0
            .empresa_del_canal(Plataforma::Facebook, pagina)
            .await?
            .map(|(e, _)| e))
    }
}

pub struct EmpresasPorApi<E>(pub Arc<E>);
impl<E: ConsultaEmpresas> Empresas for EmpresasPorApi<E> {
    /// La consulta de empresas decide tanto la lectura de errores como la entrega.
    async fn activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(self
            .0
            .estado(empresa)
            .await?
            .map(|e| e == EstadoEmpresaPublico::Activa))
    }
}

#[derive(Clone)]
pub struct AvisosPg {
    pool: PgPool,
}

impl AvisosPg {
    /// Usa el pool de la app, sin privilegios de borrado.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

const INSERTAR: &str = "INSERT INTO webhooks.webhooks_recibidos
    (proveedor,id_externo,empresa_id,contenido,recibido_en,proximo_intento_en,error)
    SELECT 'meta', externo, empresa, contenido::jsonb, now(),
           CASE WHEN empresa IS NOT NULL THEN now() END,
           CASE WHEN empresa IS NULL THEN 'sin_empresa' END
    FROM unnest($1::text[], $2::uuid[], $3::text[]) AS lote(externo,empresa,contenido)
    ON CONFLICT (proveedor,id_externo) DO NOTHING";

const TOMAR: &str = "WITH lote AS (
    SELECT id FROM webhooks.webhooks_recibidos
    WHERE proveedor = 'meta' AND empresa_id IS NOT NULL AND procesado_en IS NULL AND proximo_intento_en <= $1
    ORDER BY proximo_intento_en, id LIMIT $2 FOR UPDATE SKIP LOCKED)
    UPDATE webhooks.webhooks_recibidos a
    SET intentos = a.intentos + 1, proximo_intento_en = $1 + make_interval(secs => $3), error = NULL
    FROM lote WHERE lote.id = a.id
    RETURNING a.id, a.empresa_id, a.id_externo, a.contenido::text AS contenido, a.intentos,
              a.proximo_intento_en, a.xmin::text::bigint AS version";

// PostgreSQL 18 §5.6. La versión solo se compara durante el arriendo. Si la campaña se vinculó en ese lapso,
// un resultado anterior a la declaración no debe quedar detenido. Un éxito en curso se conserva siempre.
const CONCLUIR: &str = "UPDATE webhooks.webhooks_recibidos a
    SET procesado_en = CASE WHEN $4::text IS NULL THEN $5::timestamptz END,
        (intentos, error, proximo_intento_en) = (
            SELECT CASE WHEN revisar THEN 0 ELSE a.intentos END,
                   CASE WHEN revisar THEN NULL ELSE $4 END,
                   CASE WHEN revisar THEN now() ELSE $6::timestamptz END
            FROM (SELECT a.xmin::text::bigint <> $7
                  AND $4 IN ('sin_consentimiento_declarado','sin_campana') AS revisar) AS cruce)
    WHERE id = $1 AND intentos = $2 AND proximo_intento_en = $3 AND procesado_en IS NULL";

// Si el aviso sigue reservado, actualizar la versión basta. No se adelanta su vencimiento.
const REPROCESAR: &str = "UPDATE webhooks.webhooks_recibidos
    SET intentos = CASE WHEN error IS NULL THEN intentos ELSE 0 END,
        proximo_intento_en = CASE WHEN error IS NULL THEN proximo_intento_en ELSE now() END,
        error = NULL
    WHERE empresa_id = $1 AND procesado_en IS NULL AND recibido_en >= now() - interval '90 days'
        AND (error IN ('sin_consentimiento_declarado','sin_campana')
             OR (error IS NULL AND intentos > 0 AND proximo_intento_en IS NOT NULL))";

#[derive(FromRow)]
struct Tomado {
    id: Uuid,
    empresa_id: Uuid,
    id_externo: String,
    contenido: String,
    intentos: i16,
    version: i64,
    proximo_intento_en: OffsetDateTime,
}

impl RecibirAvisos for AvisosPg {
    /// Una sola sentencia para todo el lote. Una repetición tampoco cambia una fila ya cerrada.
    async fn guardar(&self, avisos: &[Recibido]) -> Result<(), ErrorAlmacen> {
        let externos: Vec<_> = avisos.iter().map(|a| a.externo.as_str()).collect();
        let empresas: Vec<_> = avisos.iter().map(|a| a.empresa.map(EmpresaId::valor)).collect();
        let contenidos: Vec<_> = avisos.iter().map(|a| a.contenido.as_str()).collect();
        sqlx::query(INSERTAR)
            .bind(externos)
            .bind(empresas)
            .bind(contenidos)
            .execute(&self.pool)
            .await
            .map_err(error_almacen)?;
        Ok(())
    }

    /// Devuelve solo metadatos de la empresa autorizada y una fila extra para el cursor.
    async fn errores(
        &self,
        empresa: EmpresaId,
        cursor: Option<Uuid>,
        limite: Limite,
    ) -> Result<Vec<AvisoConError>, ErrorAlmacen> {
        let filas: Vec<(Uuid, OffsetDateTime, String, String, i16)> = sqlx::query_as(
            "SELECT id, recibido_en, proveedor, error, intentos FROM webhooks.webhooks_recibidos
             WHERE empresa_id = $1 AND error IS NOT NULL AND ($2::uuid IS NULL OR id < $2)
             ORDER BY id DESC LIMIT $3",
        )
        .bind(empresa.valor())
        .bind(cursor)
        .bind(i64::from(limite.valor()) + 1)
        .fetch_all(&self.pool)
        .await
        .map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(id, recibido_en, proveedor, motivo, intentos)| AvisoConError {
                id,
                recibido_en,
                proveedor,
                motivo,
                intentos,
            })
            .collect())
    }
}

impl ColaDeAvisos for AvisosPg {
    /// La transacción implícita de TOMAR termina antes de llamar a Graph.
    async fn tomar(
        &self,
        ahora: OffsetDateTime,
        lote: i64,
        arriendo: Duration,
    ) -> Result<Vec<ReservaAviso>, ErrorAlmacen> {
        let filas: Vec<Tomado> = sqlx::query_as(TOMAR)
            .bind(ahora)
            .bind(lote)
            .bind(arriendo.as_seconds_f64())
            .fetch_all(&self.pool)
            .await
            .map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|f| ReservaAviso {
                id: f.id,
                intento: f.intentos,
                version: f.version,
                vence: f.proximo_intento_en,
                aviso: Aviso {
                    empresa: EmpresaId::desde(f.empresa_id),
                    id_externo: f.id_externo,
                    contenido: f.contenido,
                },
            })
            .collect())
    }

    /// El vencimiento distingue dos intentos del mismo número después de reactivar una fila.
    async fn concluir(
        &self,
        fila: &ReservaAviso,
        ahora: OffsetDateTime,
        error: Option<&'static str>,
        proximo: Option<OffsetDateTime>,
    ) -> Result<(), ErrorAlmacen> {
        sqlx::query(CONCLUIR)
            .bind(fila.id)
            .bind(fila.intento)
            .bind(fila.vence)
            .bind(error)
            .bind(ahora)
            .bind(proximo)
            .bind(fila.version)
            .execute(&self.pool)
            .await
            .map_err(error_almacen)?;
        Ok(())
    }

    /// El permiso especial solo dura durante la llamada a la función de purga.
    async fn purgar(&self, antes: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        sqlx::query(crate::SQL_TRABAJADOR)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        sqlx::query("SELECT webhooks.purgar_avisos($1)")
            .bind(antes)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}

/// Reactiva la cola en la misma conexión que vincula o publica la campaña. No confirma la transacción.
pub async fn reprocesar_en(tx: &mut sqlx::PgConnection, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
    sqlx::query(REPROCESAR)
        .bind(empresa.valor())
        .execute(tx)
        .await
        .map_err(error_almacen)?;
    Ok(())
}

impl ReprocesarAvisos for AvisosPg {
    /// Guardar la declaración vuelve a habilitar solo los avisos que la esperaban, dentro de los 90 días.
    fn reprocesar(
        &self,
        empresa: EmpresaId,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), ErrorAlmacen>> + Send + '_>> {
        Box::pin(async move {
            let mut conexion = self.pool.acquire().await.map_err(error_almacen)?;
            reprocesar_en(&mut conexion, empresa).await
        })
    }
}
