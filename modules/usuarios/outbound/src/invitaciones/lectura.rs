//! Lado de las consultas del adaptador de invitaciones: lee las invitaciones sin resolver de una empresa como vistas, en una
//! transacción fijada a su empresa (seguridad por fila). No usa entidades ni tipos de escritura.

use kernel::{EmpresaId, ErrorAlmacen, RolId, UsuarioId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{LeerInvitaciones, TOPE_PENDIENTES};
use usuarios_application::{InvitacionVista, RolVista};
use uuid::Uuid;

/// Lectura de invitaciones en PostgreSQL.
#[derive(Clone)]
pub struct LecturaInvitacionesPg {
    pool: PgPool,
}

impl LecturaInvitacionesPg {
    /// Arma el adaptador con el pool de conexiones de la aplicación (`crm_app`, con seguridad por fila). Lo compone `apps/api`
    /// como el [`LeerInvitaciones`] de las consultas de invitaciones.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Una invitación sin resolver, con el estado ya calculado por la base (`vencida` si su plazo pasó).
#[derive(FromRow)]
struct FilaVista {
    id: Uuid,
    email: String,
    nombre: String,
    rol_id: Uuid,
    rol_nombre: String,
    es_sistema: bool,
    acceso: String,
    estado: String,
    invitado_por: Option<Uuid>,
    envios: i32,
    expira_en: OffsetDateTime,
    creado_en: OffsetDateTime,
}

/// El texto fijo que corresponde al que leyó la base; uno desconocido es un error interno.
fn fijo(texto: &str, validos: &[&'static str]) -> Result<&'static str, ErrorAlmacen> {
    validos
        .iter()
        .find(|v| **v == texto)
        .copied()
        .ok_or_else(|| ErrorAlmacen::Interno(format!("valor de invitación desconocido: {texto}")))
}

impl FilaVista {
    /// Copia la fila a la vista, comprobando los dos textos que la vista guarda como constantes.
    fn a_vista(self) -> Result<InvitacionVista, ErrorAlmacen> {
        Ok(InvitacionVista {
            id: usuarios_domain::InvitacionId::desde(self.id),
            correo: self.email,
            nombre: self.nombre,
            rol: RolVista {
                id: RolId::desde(self.rol_id),
                nombre: self.rol_nombre,
                es_sistema: self.es_sistema,
            },
            acceso: fijo(&self.acceso, &["contrasena", "google"])?,
            estado: fijo(&self.estado, &["pendiente", "vencida"])?,
            envios: self.envios,
            invitado_por: self.invitado_por.map(UsuarioId::desde),
            expira_en: self.expira_en,
            creado_en: self.creado_en,
        })
    }
}

impl LeerInvitaciones for LecturaInvitacionesPg {
    /// Una sola sentencia, en una transacción fijada a la empresa: las pendientes (las vencidas salen marcadas como
    /// `vencida`), de la más nueva a la más vieja y hasta [`TOPE_PENDIENTES`].
    async fn pendientes(&self, empresa: EmpresaId) -> Result<Vec<InvitacionVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaVista> = sqlx::query_as(
            "SELECT i.id, i.email, i.nombre, i.rol_id, r.nombre AS rol_nombre, r.es_sistema, i.acceso,
                    CASE WHEN i.expira_en <= now() THEN 'vencida' ELSE i.estado END AS estado,
                    i.invitado_por, i.envios, i.expira_en, i.creado_en
             FROM usuarios.invitaciones i
             JOIN usuarios.roles r ON r.empresa_id = i.empresa_id AND r.id = i.rol_id
             WHERE i.empresa_id = $1 AND i.estado = 'pendiente'
             ORDER BY i.creado_en DESC, i.id DESC LIMIT $2",
        )
        .bind(empresa.valor())
        .bind(i64::from(TOPE_PENDIENTES))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaVista::a_vista).collect()
    }
}
