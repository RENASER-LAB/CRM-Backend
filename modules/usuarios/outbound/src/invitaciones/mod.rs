//! Adaptadores de salida de las invitaciones (spec 013, pieza B): PostgreSQL con seguridad por fila (`escritura` y `lectura`,
//! cada lado con su estructura), la auditoría de cada cambio, y lo de afuera que usa el caso de uso: la hora, el generador de
//! tokens, el correo (por el módulo de notificaciones) y la cuenta de Keycloak.

/// Lo que se lee de una invitación escrita con `RETURNING`: sus datos, el nombre de su rol y los valores de ANTES (`old.`,
/// PostgreSQL 18; en un `INSERT` vienen vacíos), que es lo que necesita la auditoría para anotar solo lo que cambió. Nunca
/// trae el hash del token. Es una macro para que el SQL quede fijo al compilar (sqlx 0.9 solo acepta `&'static str`).
macro_rules! invitacion_escrita_sql {
    ($($escritura:tt)+) => {
        concat!(
            "WITH escrita AS (",
            $($escritura)+,
            " RETURNING empresa_id, id, email, nombre, rol_id, acceso, estado, invitado_por, envios, expira_en, creado_en,
                         old.envios AS envios_antes, old.expira_en AS expira_antes, old.estado AS estado_antes)
             SELECT e.id, e.empresa_id, e.email, e.nombre, e.rol_id, r.nombre AS rol_nombre, r.es_sistema AS rol_es_sistema,
                    e.acceso, e.estado,
                    e.invitado_por, e.envios, e.expira_en, e.creado_en, e.envios_antes, e.expira_antes, e.estado_antes
             FROM escrita e
             JOIN usuarios.roles r ON r.empresa_id = e.empresa_id AND r.id = e.rol_id"
        )
    };
}

mod auditoria;
mod correo;
mod escritura;
mod filas;
mod keycloak;
mod lectura;
mod sistema;

pub use correo::InvitacionesPorCorreo;
pub use escritura::EscrituraInvitacionesPg;
pub(crate) use escritura::anular_las_de_administrador;
pub use keycloak::{ConfigCuentas, CuentasKeycloak, ErrorConfigCuentas};
pub use lectura::LecturaInvitacionesPg;
pub use sistema::{RelojDeInvitaciones, TokensAleatorios};
