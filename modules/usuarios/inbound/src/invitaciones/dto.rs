//! Lo que entra y sale por HTTP en las invitaciones, separado de los tipos del caso de uso (ARCH-03). El token nunca sale en una
//! respuesta: solo viaja en el correo.

use crate::dto::MiembroDto;
use kernel::RolId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use usuarios_application::{AceptadaVista, InvitacionVista, InvitarPersona};
use uuid::Uuid;

/// Cuerpo de `POST …/invitaciones`. `acceso` es `contrasena` o `google`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvitarDto {
    correo: String,
    nombre: String,
    rol_id: Uuid,
    acceso: String,
}

impl From<InvitarDto> for InvitarPersona {
    fn from(d: InvitarDto) -> Self {
        Self {
            correo: d.correo,
            nombre: d.nombre,
            rol_id: RolId::desde(d.rol_id),
            acceso: d.acceso,
        }
    }
}

/// Cuerpo de `POST /v1/invitaciones/aceptar`: el token del correo.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AceptarDto {
    pub token: String,
}

/// El rol de una invitación en la respuesta.
#[derive(Serialize)]
pub struct RolInvitacionDto {
    id: Uuid,
    nombre: String,
}

/// Una invitación en la respuesta. `estado` es `pendiente`, `vencida`, `aceptada` o `anulada`.
#[derive(Serialize)]
pub struct InvitacionDto {
    id: Uuid,
    correo: String,
    nombre: String,
    rol: RolInvitacionDto,
    acceso: &'static str,
    estado: &'static str,
    envios: i32,
    invitado_por: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    expira_en: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<InvitacionVista> for InvitacionDto {
    fn from(i: InvitacionVista) -> Self {
        Self {
            id: i.id.valor(),
            correo: i.correo,
            nombre: i.nombre,
            rol: RolInvitacionDto {
                id: i.rol.id.valor(),
                nombre: i.rol.nombre,
            },
            acceso: i.acceso,
            estado: i.estado,
            envios: i.envios,
            invitado_por: i.invitado_por.map(kernel::UsuarioId::valor),
            expira_en: i.expira_en,
            creado_en: i.creado_en,
        }
    }
}

/// Lo que responde aceptar: la empresa a la que entró y cómo quedó su membresía.
#[derive(Serialize)]
pub struct AceptadaDto {
    empresa_id: Uuid,
    miembro: MiembroDto,
}

impl From<AceptadaVista> for AceptadaDto {
    fn from(a: AceptadaVista) -> Self {
        Self {
            empresa_id: a.empresa_id.valor(),
            miembro: a.miembro.into(),
        }
    }
}
