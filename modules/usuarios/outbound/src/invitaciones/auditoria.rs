//! Cómo se anota en `usuarios.auditoria` cada cambio de invitaciones (013-R9): arma el evento común de [`kernel`] con lo que
//! cambió, dentro de la transacción del cambio. Sin el correo ni el nombre (datos personales) ni el token: `cambios` lleva ids,
//! el acceso, el estado y las fechas. La inserción es la de `membresias`: [`crate::auditoria::anotar`].

use super::filas::FilaInvitacion;
use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Lo que cambia es la invitación: su `entidad_id` es el id de la invitación, como la nombra la API.
const ENTIDAD: &str = "invitacion";

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de invitación inválida: {e}"))
}

/// La fecha como texto RFC 3339, o nulo si no hay.
fn fecha(t: Option<OffsetDateTime>) -> Value {
    t.and_then(|t| t.format(&Rfc3339).ok())
        .map_or(Value::Null, Value::String)
}

/// El evento de esta invitación con los `cambios` dados.
fn evento(autor: &Autor, f: &FilaInvitacion, accion: &'static str, cambios: Cambios) -> EventoAuditoria {
    EventoAuditoria::nuevo(EmpresaId::desde(f.empresa_id), autor.clone(), accion, ENTIDAD)
        .sobre(f.id)
        .con_cambios(cambios)
}

impl FilaInvitacion {
    /// Invitar: antes no había nada; después, el rol, el acceso, el estado y cuándo vence.
    pub(crate) fn al_invitar(&self, autor: &Autor) -> Result<EventoAuditoria, ErrorAlmacen> {
        let despues = json!({
            "rol_id": self.rol_id, "acceso": self.acceso, "estado": "pendiente", "envios": self.envios, "expira_en": fecha(Some(self.expira_en))
        });
        let c = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
        Ok(evento(autor, self, "invitar", c))
    }

    /// Reenviar: cuántos envíos llevaba y cuántos lleva, y el plazo de antes y el nuevo.
    pub(crate) fn al_reenviar(&self, autor: &Autor) -> Result<EventoAuditoria, ErrorAlmacen> {
        let c = Cambios::diferencias([
            ("envios", json!(self.envios_antes), json!(self.envios)),
            ("expira_en", fecha(self.expira_antes), fecha(Some(self.expira_en))),
        ])
        .map_err(interno)?;
        Ok(evento(autor, self, "reenviar", c))
    }

    /// Anular y aceptar: el estado de antes y el de ahora.
    pub(crate) fn al_cambiar_estado(
        &self,
        autor: &Autor,
        accion: &'static str,
    ) -> Result<EventoAuditoria, ErrorAlmacen> {
        let c = Cambios::diferencias([("estado", json!(self.estado_antes), json!(self.estado))])
            .map_err(interno)?;
        Ok(evento(autor, self, accion, c))
    }
}
