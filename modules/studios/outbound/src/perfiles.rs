//! El perfil creativo de cada marca en PostgreSQL (041-R12), con versión para que dos personas no se pisen. Implementa
//! [`GuardarPerfil`]; lo usan guardar el perfil (comando) y el procesador (leerlo para el encargo del agente).

use crate::auditoria::{ENTIDAD_PERFIL, anotar};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::json;
use sqlx::{FromRow, PgPool};
use studios_application::ports::outbound::{Cambio, DatosAuditoria, GuardarPerfil};
use studios_domain::PerfilMarca;

/// Crea el perfil de una marca que no lo tenía (versión 1); si ya existe no inserta nada.
const SQL_CREAR: &str = "INSERT INTO studios.perfiles_marca
    (empresa_id, marca_id, publico, voz, paleta, tipografia, ofertas, referencias, actualizado_por)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (empresa_id, marca_id) DO NOTHING";
/// Cambia el perfil solo si la versión sigue siendo la leída.
const SQL_CAMBIAR: &str =
    "UPDATE studios.perfiles_marca SET publico = $3, voz = $4, paleta = $5, tipografia = $6,
        ofertas = $7, referencias = $8, version = version + 1, actualizado_por = $9, actualizado_en = now()
    WHERE empresa_id = $1 AND marca_id = $2 AND version = $10";
const SQL_LEER: &str = "SELECT publico, voz, paleta, tipografia, ofertas, referencias, version
    FROM studios.perfiles_marca WHERE empresa_id = $1 AND marca_id = $2";

/// Perfiles de marca en PostgreSQL.
#[derive(Clone)]
pub struct PerfilesPg {
    pool: PgPool,
}

impl PerfilesPg {
    /// Usa el pool de `crm_app` que arma `apps/api`.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Una fila de `perfiles_marca`.
#[derive(FromRow)]
struct FilaPerfil {
    publico: String,
    voz: String,
    paleta: String,
    tipografia: String,
    ofertas: String,
    referencias: String,
    version: i32,
}

impl GuardarPerfil for PerfilesPg {
    /// Versión 0: crea (si alguien lo creó antes, `Conflicto`). Otra versión: cambia solo si coincide con la guardada.
    async fn guardar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        p: &PerfilMarca,
        version_leida: i32,
        auditoria: &DatosAuditoria,
    ) -> Result<Cambio, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let base = if version_leida == 0 {
            sqlx::query(SQL_CREAR)
        } else {
            sqlx::query(SQL_CAMBIAR)
        };
        let mut q = base
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(&p.publico)
            .bind(&p.voz)
            .bind(&p.paleta)
            .bind(&p.tipografia)
            .bind(&p.ofertas)
            .bind(&p.referencias)
            .bind(auditoria.usuario);
        if version_leida != 0 {
            q = q.bind(version_leida);
        }
        if q.execute(&mut *tx).await.map_err(error_almacen)?.rows_affected() != 1 {
            return Ok(Cambio::Conflicto);
        }
        let cambios = json!({"despues": {"marca": marca.valor(), "version": version_leida + 1}});
        anotar(
            &mut tx,
            empresa,
            auditoria,
            ENTIDAD_PERFIL,
            marca.valor(),
            cambios,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(Cambio::Hecho)
    }

    /// El perfil guardado con su versión; sin perfil, uno vacío con versión 0.
    async fn leer(&self, empresa: EmpresaId, marca: MarcaId) -> Result<(PerfilMarca, i32), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaPerfil> = sqlx::query_as(SQL_LEER)
            .bind(empresa.valor())
            .bind(marca.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map_or((PerfilMarca::default(), 0), |f| {
            let perfil = PerfilMarca {
                publico: f.publico,
                voz: f.voz,
                paleta: f.paleta,
                tipografia: f.tipografia,
                ofertas: f.ofertas,
                referencias: f.referencias,
            };
            (perfil, f.version)
        }))
    }
}
