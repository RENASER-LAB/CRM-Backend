//! Cómo se anota en `empresas.auditoria` cada cambio de una marca (issue #132): arma el evento común de [`kernel`] con lo que
//! cambió. Lo usa `escritura.rs` dentro de la transacción del cambio, con [`crate::auditoria::anotar`].

use super::filas::FilaMarca;
use crate::auditoria::interno;
use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, EventoAuditoria};
use serde_json::{Value, json};
use sqlx::FromRow;

/// Lo que cambió es siempre una marca.
const ENTIDAD: &str = "marca";

/// Una marca tal como quedó tras un `UPDATE`, con los valores de antes (ver `con_antes_marca!`).
#[derive(FromRow)]
pub(super) struct CambioMarca {
    #[sqlx(flatten)]
    pub(super) ahora: FilaMarca,
    antes_nombre: String,
    antes_nombre_corto: String,
    antes_color: String,
    antes_hashtag: Option<String>,
    antes_plantilla_render: Option<String>,
    antes_estado: String,
}

/// El evento de una marca, en la auditoría de su empresa.
fn evento(autor: &Autor, fila: &FilaMarca, accion: &'static str, cambios: Cambios) -> EventoAuditoria {
    EventoAuditoria::nuevo(EmpresaId::desde(fila.empresa_id), autor.clone(), accion, ENTIDAD)
        .sobre(fila.id)
        .con_cambios(cambios)
}

/// Crear: antes no había nada; después, lo que se guardó.
pub(super) fn al_crear(autor: &Autor, f: &FilaMarca) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "nombre": f.nombre, "nombre_corto": f.nombre_corto, "color": f.color, "hashtag": f.hashtag,
        "plantilla_render": f.plantilla_render, "estado": f.estado,
    });
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(evento(autor, f, "crear", cambios))
}

impl CambioMarca {
    /// Editar: solo lo que de verdad cambió. `None` si se pidió lo mismo que ya había: no hay nada que anotar.
    pub(super) fn al_editar(&self, autor: &Autor) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
        let f = &self.ahora;
        let cambios = Cambios::diferencias([
            ("nombre", json!(self.antes_nombre), json!(f.nombre)),
            (
                "nombre_corto",
                json!(self.antes_nombre_corto),
                json!(f.nombre_corto),
            ),
            ("color", json!(self.antes_color), json!(f.color)),
            ("hashtag", json!(self.antes_hashtag), json!(f.hashtag)),
            (
                "plantilla_render",
                json!(self.antes_plantilla_render),
                json!(f.plantilla_render),
            ),
        ])
        .map_err(interno)?;
        Ok((!cambios.es_vacio()).then(|| evento(autor, f, "editar", cambios)))
    }

    /// Archivar o activar: el estado de antes y el de ahora. `None` si ya estaba en ese estado.
    pub(super) fn al_cambiar_estado(&self, autor: &Autor) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
        let f = &self.ahora;
        if self.antes_estado == f.estado {
            return Ok(None);
        }
        let accion = if f.estado == "archivada" {
            "archivar"
        } else {
            "activar"
        };
        let cambios =
            Cambios::diferencias([("estado", json!(self.antes_estado), json!(f.estado))]).map_err(interno)?;
        Ok(Some(evento(autor, f, accion, cambios)))
    }
}
