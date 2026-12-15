//! Cómo se anota en `usuarios.auditoria` cada cambio de membresías (013-R9): arma el evento común de [`kernel`] con lo
//! que cambió. Lo usa `escritura.rs` dentro de la transacción del cambio; las sentencias son las de
//! `plataforma::auditoria`. No se guardan el correo ni el nombre de la persona (datos personales): la fila dice quién
//! con el id de la persona.

use crate::filas::FilaMiembro;
use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// El `INSERT` en `usuarios.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("usuarios");
/// El `SELECT` de una página de `usuarios.auditoria`.
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("usuarios");

/// Lo que cambia es una membresía, que dentro de una empresa es única por persona: su `entidad_id` es el id de la
/// persona, como la nombra la API (`…/usuarios/{usuario}`).
const ENTIDAD: &str = "membresia";

/// Una membresía tal como quedó tras escribirla, con el rol y el estado de antes (vacíos si se acaba de crear). Es lo que
/// devuelve `miembro_escrito_sql!`.
#[derive(FromRow)]
pub(crate) struct FilaCambio {
    #[sqlx(flatten)]
    pub(crate) fila: FilaMiembro,
    rol_antes: Option<Uuid>,
    estado_antes: Option<String>,
}

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de membresía inválida: {e}"))
}

impl FilaCambio {
    /// El evento de esta membresía: `entidad_id` es la persona.
    fn evento(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        accion: &'static str,
        cambios: Cambios,
    ) -> EventoAuditoria {
        EventoAuditoria::nuevo(empresa, autor.clone(), accion, ENTIDAD)
            .sobre(self.fila.usuario_id)
            .con_cambios(cambios)
    }

    /// Agregar: antes no había nada; después, el rol y el estado con que quedó.
    pub(crate) fn al_agregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
    ) -> Result<EventoAuditoria, ErrorAlmacen> {
        let despues = json!({"rol_id": self.fila.rol_id, "estado": self.fila.estado});
        let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
        Ok(self.evento(autor, empresa, "agregar", cambios))
    }

    /// Cambiar el rol: el rol de antes y el de ahora. `None` si el rol es el mismo que ya tenía: sube la versión, pero no
    /// hay nada que anotar.
    pub(crate) fn al_cambiar_rol(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
    ) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
        let cambios = Cambios::diferencias([("rol_id", json!(self.rol_antes), json!(self.fila.rol_id))])
            .map_err(interno)?;
        if cambios.es_vacio() {
            return Ok(None);
        }
        Ok(Some(self.evento(autor, empresa, "cambiar_rol", cambios)))
    }

    /// Suspender o activar: el estado de antes y el de ahora. `None` si ya estaba en ese estado: no cambió nada, no se
    /// anota nada.
    pub(crate) fn al_cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
    ) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
        if self.estado_antes.as_deref() == Some(self.fila.estado.as_str()) {
            return Ok(None);
        }
        let accion = if self.fila.estado == "suspendida" {
            "suspender"
        } else {
            "activar"
        };
        let cambios = Cambios::diferencias([("estado", json!(self.estado_antes), json!(self.fila.estado))])
            .map_err(interno)?;
        Ok(Some(self.evento(autor, empresa, accion, cambios)))
    }
}

/// Inserta el evento en la transacción en curso, que ya está fijada a su empresa.
pub(crate) async fn anotar(
    transaccion: &mut PgConnection,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    plataforma::auditoria::insertar(transaccion, SQL_INSERTAR, evento).await
}
