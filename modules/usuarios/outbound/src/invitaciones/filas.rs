//! La fila de una invitación escrita (con su rol y los valores de antes) y cómo se vuelve entidad. Solo la usa el lado de
//! los comandos; las consultas leen su propia forma en `lectura.rs`.

use kernel::{EmpresaId, ErrorAlmacen, RolId, UsuarioId};
use sqlx::FromRow;
use time::OffsetDateTime;
use usuarios_application::ports::outbound::InvitacionGuardada;
use usuarios_domain::{
    AccesoInvitado, Correo, ErrorDato, EstadoInvitacion, Invitacion, InvitacionId, NombrePersona,
    es_rol_administrador,
};
use uuid::Uuid;

/// Una invitación tal como la devuelve `invitacion_escrita_sql!` o la lectura por token.
#[derive(FromRow)]
pub(crate) struct FilaInvitacion {
    pub(crate) id: Uuid,
    pub(crate) empresa_id: Uuid,
    pub(crate) email: String,
    pub(crate) nombre: String,
    pub(crate) rol_id: Uuid,
    #[sqlx(default)]
    pub(crate) rol_nombre: String,
    #[sqlx(default)]
    pub(crate) rol_es_sistema: bool,
    pub(crate) acceso: String,
    pub(crate) estado: String,
    pub(crate) invitado_por: Option<Uuid>,
    pub(crate) envios: i32,
    pub(crate) expira_en: OffsetDateTime,
    pub(crate) creado_en: OffsetDateTime,
    #[sqlx(default)]
    pub(crate) envios_antes: Option<i32>,
    #[sqlx(default)]
    pub(crate) expira_antes: Option<OffsetDateTime>,
    #[sqlx(default)]
    pub(crate) estado_antes: Option<String>,
}

/// Error de una fila que no cumple las reglas del dominio: interno, no un dato válido.
fn corrupto(e: ErrorDato) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("fila de invitación inválida: {e}"))
}

impl FilaInvitacion {
    /// Vuelve a validar lo que viene de la base y arma la entidad.
    pub(crate) fn a_invitacion(&self) -> Result<Invitacion, ErrorAlmacen> {
        Ok(Invitacion {
            id: InvitacionId::desde(self.id),
            empresa: EmpresaId::desde(self.empresa_id),
            correo: Correo::nuevo(&self.email).map_err(corrupto)?,
            nombre: NombrePersona::nuevo(&self.nombre).map_err(corrupto)?,
            rol: RolId::desde(self.rol_id),
            acceso: AccesoInvitado::desde_texto(&self.acceso).map_err(corrupto)?,
            estado: EstadoInvitacion::desde_texto(&self.estado).map_err(corrupto)?,
            invitado_por: self.invitado_por.map(UsuarioId::desde),
            envios: self.envios,
            expira_en: self.expira_en,
            creado_en: self.creado_en,
        })
    }

    /// La invitación con el nombre de su rol, que es lo que devuelven los comandos de escritura.
    pub(crate) fn a_guardada(self) -> Result<InvitacionGuardada, ErrorAlmacen> {
        Ok(InvitacionGuardada {
            invitacion: self.a_invitacion()?,
            rol_nombre: self.rol_nombre,
            rol_es_sistema: self.rol_es_sistema,
        })
    }

    /// ¿El rol de esta invitación es el de Administrador? ([`es_rol_administrador`], con los datos de la base.)
    pub(crate) fn es_administrador(&self) -> bool {
        es_rol_administrador(&self.rol_nombre, self.rol_es_sistema)
    }
}
