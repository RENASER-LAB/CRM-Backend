//! Adaptador de salida de identidad: enlaces en PostgreSQL (esquema `identidad`), introspección con Keycloak y el
//! puente a la API de usuarios. Implementa los puertos de `identidad-application`.

mod introspeccion;

pub use introspeccion::{ConfigKeycloak, ErrorConfig, IntrospeccionKeycloak};

use identidad_application::ports::{Identidades, PersonasDelCrm};
use kernel::{ErrorAlmacen, Membresia, UsuarioId};
use plataforma::bd::error_almacen;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use std::sync::Arc;
use usuarios_api::ConsultaPersonas;
use uuid::Uuid;

/// Las migraciones del módulo. `apps/api` las corre después de las de usuarios, por la clave foránea a sus personas.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "identidad";

/// Enlaces de cuentas de Keycloak en PostgreSQL.
#[derive(Clone)]
pub struct RepoIdentidadesPg {
    pool: PgPool,
}

impl RepoIdentidadesPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl Identidades for RepoIdentidadesPg {
    /// Busca por la clave (emisor, sujeto).
    async fn persona_de(&self, emisor: &str, sujeto: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        let id: Option<Uuid> = sqlx::query_scalar(
            "SELECT usuario_id FROM identidad.identidades WHERE emisor = $1 AND sujeto = $2",
        )
        .bind(emisor)
        .bind(sujeto)
        .fetch_optional(&self.pool)
        .await
        .map_err(error_almacen)?;
        Ok(id.map(UsuarioId::desde))
    }

    /// `ON CONFLICT DO NOTHING` y vuelve a leer: si dos pedidos enlazan a la vez, ambos ven el mismo enlace.
    async fn enlazar(
        &self,
        emisor: &str,
        sujeto: &str,
        persona: UsuarioId,
    ) -> Result<UsuarioId, ErrorAlmacen> {
        sqlx::query(
            "INSERT INTO identidad.identidades (emisor, sujeto, usuario_id) VALUES ($1, $2, $3)
             ON CONFLICT (emisor, sujeto) DO NOTHING",
        )
        .bind(emisor)
        .bind(sujeto)
        .bind(persona.valor())
        .execute(&self.pool)
        .await
        .map_err(error_almacen)?;
        self.persona_de(emisor, sujeto)
            .await?
            .ok_or_else(|| ErrorAlmacen::Interno("el enlace recién guardado no aparece".into()))
    }
}

/// [`PersonasDelCrm`] sobre la API pública de usuarios ([`ConsultaPersonas`]): identidad no lee sus tablas (ARCH-04).
/// `apps/api` le pasa el servicio de usuarios.
pub struct PersonasPorApi<C>(pub Arc<C>);

impl<C: ConsultaPersonas> PersonasDelCrm for PersonasPorApi<C> {
    async fn por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        self.0.por_correo(correo).await
    }

    async fn membresias(&self, persona: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        self.0.membresias(persona).await
    }
}
