//! Cómo se anota en `usuarios.auditoria` cada cambio de membresías y de permisos de un rol (013-R9): arma el evento
//! común de [`kernel`] con lo que cambió. Lo usa `escritura.rs` dentro de la transacción del cambio; las sentencias son las de
//! `plataforma::auditoria`. No se guardan el correo ni el nombre de la persona (datos personales): la fila dice quién
//! con el id de la persona.

use crate::filas::FilaMiembro;
use kernel::{
    Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria, MarcaId, RolId, UsuarioId,
};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};
use usuarios_application::ports::outbound::ErrorGuardar;
use usuarios_domain::{Facultad, es_rol_administrador};
use uuid::Uuid;

/// El `INSERT` en `usuarios.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("usuarios");
/// El `SELECT` de una página de `usuarios.auditoria`.
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("usuarios");

/// Lo que cambia es una membresía, que dentro de una empresa es única por persona: su `entidad_id` es el id de la
/// persona, como la nombra la API (`…/usuarios/{usuario}`).
const ENTIDAD: &str = "membresia";

/// Lo que cambia al guardar los permisos de un rol es el rol: su `entidad_id` es el id del rol, como lo nombra la API
/// (`…/roles/{rol}/permisos`).
const ENTIDAD_ROL: &str = "rol";

/// Una membresía tal como quedó tras escribirla, con el rol y el estado de antes (vacíos si se acaba de crear). Es lo que
/// devuelve `miembro_escrito_sql!`.
#[derive(FromRow)]
pub(crate) struct FilaCambio {
    #[sqlx(flatten)]
    pub(crate) fila: FilaMiembro,
    rol_antes: Option<Uuid>,
    estado_antes: Option<String>,
    rol_antes_nombre: Option<String>,
    rol_antes_es_sistema: Option<bool>,
}

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de membresía inválida: {e}"))
}

impl FilaCambio {
    /// Aplica la regla del Administrador ([`Facultad::puede_cambiar_rol`]) a esta escritura, con el rol de antes (vacío si se
    /// acaba de crear) y el de ahora que trae la propia fila: son los de la misma transacción que escribió. Quien llama sale
    /// con el error y sin confirmar, así que la escritura se deshace.
    pub(crate) fn exigir_administrador(&self, facultad: Facultad) -> Result<(), ErrorGuardar> {
        let antes = self
            .rol_antes_nombre
            .as_deref()
            .map(|n| es_rol_administrador(n, self.rol_antes_es_sistema.unwrap_or(false)));
        if facultad.puede_cambiar_rol(antes, self.fila.es_administrador()) {
            Ok(())
        } else {
            Err(ErrorGuardar::SoloAdministrador)
        }
    }

    /// ¿Esta escritura dejó a la persona sin ser un Administrador ACTIVO, habiéndolo sido antes? Es lo que obliga a cuidar que la
    /// empresa conserve uno y a anular las invitaciones de Administrador que esa persona dejó pendientes. Un cambio de rol de
    /// alguien ya suspendido no cuenta (ya había dejado de serlo).
    pub(crate) fn dejo_de_administrar(&self) -> bool {
        let era = self.estado_antes.as_deref() == Some("activa")
            && self
                .rol_antes_nombre
                .as_deref()
                .is_some_and(|n| es_rol_administrador(n, self.rol_antes_es_sistema.unwrap_or(false)));
        era && !(self.fila.es_administrador() && self.fila.estado == "activa")
    }

    /// La misma regla del Administrador ([`Facultad::puede_cambiar_rol`]) para suspender o reactivar: el rol no cambia, así que
    /// el de antes y el de ahora son el que tiene la fila. Quien llama sale con el error y sin confirmar.
    pub(crate) fn exigir_administrador_en_estado(&self, facultad: Facultad) -> Result<(), ErrorGuardar> {
        let es_administrador = self.fila.es_administrador();
        if facultad.puede_cambiar_rol(Some(es_administrador), es_administrador) {
            Ok(())
        } else {
            Err(ErrorGuardar::SoloAdministrador)
        }
    }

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

/// El evento de cambiar los permisos de un rol: en `antes`, los permisos que tenía y ya no (`permisos_quitados`); en
/// `despues`, los que no tenía y ahora sí (`permisos_agregados`). Solo lleva la lista que no está vacía. `None` si no se
/// quitó ni se agregó ninguno (pidió los mismos que ya tenía): sube la versión del rol, pero no hay nada que anotar.
/// Los códigos vienen de lo que la propia sentencia borró e insertó, en orden alfabético.
pub(crate) fn al_cambiar_permisos(
    autor: &Autor,
    empresa: EmpresaId,
    rol: RolId,
    quitados: &[String],
    agregados: &[String],
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    if quitados.is_empty() && agregados.is_empty() {
        return Ok(None);
    }
    let lista = |clave: &str, codigos: &[String]| match codigos.is_empty() {
        true => json!({}),
        false => json!({ clave: codigos }),
    };
    let cambios = Cambios::nuevo(
        lista("permisos_quitados", quitados),
        lista("permisos_agregados", agregados),
    )
    .map_err(interno)?;
    Ok(Some(
        EventoAuditoria::nuevo(empresa, autor.clone(), "cambiar_permisos", ENTIDAD_ROL)
            .sobre(rol.valor())
            .con_cambios(cambios),
    ))
}

/// El evento de asignar marcas a una persona: las marcas que tenía y las que tiene ahora (ordenadas), en el campo `marcas`.
/// Es sobre la membresía, como los otros cambios de la persona: su `entidad_id` es el id de la persona. `None` si el
/// conjunto no cambió (repetir el mismo `PUT`): no hay nada que anotar.
pub(crate) fn al_asignar_marcas(
    autor: &Autor,
    empresa: EmpresaId,
    usuario: UsuarioId,
    antes: &[MarcaId],
    despues: &[MarcaId],
) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
    let cambios = Cambios::diferencias([("marcas", json!(antes), json!(despues))]).map_err(interno)?;
    if cambios.es_vacio() {
        return Ok(None);
    }
    Ok(Some(
        EventoAuditoria::nuevo(empresa, autor.clone(), "asignar_marcas", ENTIDAD)
            .sobre(usuario.valor())
            .con_cambios(cambios),
    ))
}

/// Inserta el evento en la transacción en curso, que ya está fijada a su empresa.
pub(crate) async fn anotar(
    transaccion: &mut PgConnection,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    plataforma::auditoria::insertar(transaccion, SQL_INSERTAR, evento).await
}
