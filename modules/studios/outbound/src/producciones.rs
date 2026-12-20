//! Escribir producciones en PostgreSQL: crear idempotente por clave y cambiar con control de versión, con la auditoría y la
//! revisión en la misma transacción (041-R1, R10, R14). Implementa [`EscribirProducciones`] y [`BuscarProduccion`]; los usan
//! los comandos de `studios-application`. Cada operación corre en la transacción de su empresa (seguridad por fila).

use crate::auditoria::{ENTIDAD_PRODUCCION, anotar};
use crate::filas::{FilaProduccion, SQL_PRODUCCION};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::json;
use sqlx::PgPool;
use studios_application::ports::outbound::{
    BuscarProduccion, Cambio, Creada, DatosAuditoria, EscribirProducciones, NuevaRevision,
};
use studios_domain::Produccion;
use uuid::Uuid;

/// Inserta la producción; si la clave ya existía en la empresa no inserta nada (idempotencia).
const SQL_CREAR: &str = "INSERT INTO studios.producciones
    (id, empresa_id, marca_id, solicitante_id, modo, formato, orden, duracion_ms, presupuesto_tokens, clave)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
    ON CONFLICT (empresa_id, clave) DO NOTHING RETURNING id";
const SQL_POR_CLAVE: &str = "SELECT id FROM studios.producciones WHERE empresa_id = $1 AND clave = $2";
const SQL_MATERIAL: &str = "INSERT INTO studios.produccion_materiales (empresa_id, produccion_id, material_id, orden)
    VALUES ($1, $2, $3, $4)";

/// Guarda el estado nuevo solo si la versión sigue siendo la leída; sube la versión y suelta el arriendo y la espera.
const SQL_CAMBIAR: &str = "UPDATE studios.producciones SET estado = $4, etapa = $5, nota = $6, correcciones = $7, pasos = $8,
        ruta_video = $9, iniciado_en = $10, version = version + 1, arriendo_hasta = NULL, espera_hasta = NULL,
        actualizado_en = now()
    WHERE empresa_id = $1 AND id = $2 AND version = $3";
const SQL_REVISION: &str = "INSERT INTO studios.produccion_revisiones
    (empresa_id, produccion_id, revisor_id, decision, nota, decidida_en) VALUES ($1, $2, $3, $4, $5, $6)";

/// Escritura de producciones en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraProduccionesPg {
    pool: PgPool,
}

impl EscrituraProduccionesPg {
    /// Usa el pool de `crm_app` que arma `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl EscribirProducciones for EscrituraProduccionesPg {
    /// Inserta la producción con sus materiales y su auditoría; si la clave ya existía devuelve esa producción sin crear otra.
    async fn crear(&self, p: &Produccion, auditoria: &DatosAuditoria) -> Result<Creada, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, p.empresa()).await?;
        let creado: Option<Uuid> = sqlx::query_scalar(SQL_CREAR)
            .bind(p.id())
            .bind(p.empresa().valor())
            .bind(p.marca().valor())
            .bind(p.solicitante())
            .bind(p.modo().como_texto())
            .bind(p.formato().como_texto())
            .bind(p.orden())
            .bind(i32::try_from(p.duracion_ms()).map_err(|_| ErrorAlmacen::Interno("duración fuera de rango".into()))?)
            .bind(p.presupuesto_tokens().and_then(|v| i64::try_from(v).ok()))
            .bind(&p.guardada().datos.clave)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(id) = creado else {
            let existente: Uuid = sqlx::query_scalar(SQL_POR_CLAVE)
                .bind(p.empresa().valor())
                .bind(&p.guardada().datos.clave)
                .fetch_optional(&mut *tx)
                .await
                .map_err(error_almacen)?
                // La otra transacción que tenía la clave se deshizo: que quien llama reintente.
                .ok_or(ErrorAlmacen::NoDisponible)?;
            return Ok(Creada { id: existente, nueva: false });
        };
        for (i, material) in p.materiales().iter().enumerate() {
            sqlx::query(SQL_MATERIAL)
                .bind(p.empresa().valor())
                .bind(id)
                .bind(material)
                .bind(i16::try_from(i + 1).map_err(|_| ErrorAlmacen::Interno("demasiados materiales".into()))?)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        let cambios = json!({"despues": {"estado": "pendiente", "marca": p.marca().valor(), "modo": p.modo().como_texto()}});
        anotar(&mut tx, p.empresa(), auditoria, ENTIDAD_PRODUCCION, id, cambios).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Creada { id, nueva: true })
    }

    /// Guarda el cambio de estado con `SQL_CAMBIAR` (condicionado a la versión leída), la revisión si la hay y la auditoría.
    /// Sin fila tocada devuelve `Conflicto` y no escribe nada.
    async fn cambiar(
        &self,
        p: &Produccion,
        version_leida: i32,
        revision: Option<&NuevaRevision>,
        auditoria: &DatosAuditoria,
    ) -> Result<Cambio, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, p.empresa()).await?;
        let g = p.guardada();
        let tocadas = sqlx::query(SQL_CAMBIAR)
            .bind(p.empresa().valor())
            .bind(p.id())
            .bind(version_leida)
            .bind(p.estado().como_texto())
            .bind(p.etapa().como_texto())
            .bind(p.nota())
            .bind(i16::from(p.correcciones()))
            .bind(i16::try_from(p.pasos()).unwrap_or(i16::MAX))
            .bind(p.ruta_video())
            .bind(g.iniciado_en)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        if tocadas != 1 {
            return Ok(Cambio::Conflicto);
        }
        if let Some(r) = revision {
            sqlx::query(SQL_REVISION)
                .bind(p.empresa().valor())
                .bind(p.id())
                .bind(r.revisor)
                .bind(r.decision)
                .bind(r.nota.as_deref())
                .bind(r.decidida_en)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        let cambios = json!({"despues": {"estado": p.estado().como_texto(), "version": version_leida + 1}});
        anotar(&mut tx, p.empresa(), auditoria, ENTIDAD_PRODUCCION, p.id(), cambios).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Cambio::Hecho)
    }
}

impl BuscarProduccion for EscrituraProduccionesPg {
    /// Lee la producción completa de la empresa con `SQL_PRODUCCION`; la de otra empresa no aparece (seguridad por fila).
    async fn buscar(&self, empresa: EmpresaId, id: Uuid) -> Result<Option<Produccion>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaProduccion> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("{SQL_PRODUCCION} WHERE p.empresa_id = $1 AND p.id = $2")))
                .bind(empresa.valor())
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaProduccion::a_produccion).transpose()
    }
}
