//! Cómo se anota en `empresas.auditoria` cada cambio de empresas (013-R9): arma el evento común de [`kernel`] con lo que
//! cambió. Lo usa `escritura.rs` dentro de la transacción del cambio; las sentencias son las de `plataforma::auditoria`.

use crate::filas::Fila;
use kernel::{Autor, Cambios, EmpresaId, ErrorAlmacen, ErrorAuditoria, EventoAuditoria};
use serde_json::{Value, json};
use sqlx::{FromRow, PgConnection};

/// El `INSERT` en `empresas.auditoria`.
pub(crate) const SQL_INSERTAR: &str = plataforma::sql_insertar_auditoria!("empresas");
/// El `SELECT` de una página de `empresas.auditoria`.
pub(crate) const SQL_LEER: &str = plataforma::sql_leer_auditoria!("empresas");

/// Lo que cambió es siempre una empresa.
const ENTIDAD: &str = "empresa";

/// Una empresa tal como quedó tras un `UPDATE`, con los valores de antes (ver `con_antes!`).
#[derive(FromRow)]
pub(crate) struct Cambio {
    #[sqlx(flatten)]
    pub(crate) ahora: Fila,
    antes_nombre: String,
    antes_ruc: Option<String>,
    antes_zona_horaria: String,
    antes_estado: String,
}

/// Un error de armar el evento es una falla nuestra, no del dato: interno.
pub(crate) fn interno(e: ErrorAuditoria) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("auditoría de empresa inválida: {e}"))
}

/// El evento de una empresa: su id es el de la empresa (la fila es de su propia empresa).
fn evento(autor: &Autor, empresa: EmpresaId, accion: &'static str, cambios: Cambios) -> EventoAuditoria {
    EventoAuditoria::nuevo(empresa, autor.clone(), accion, ENTIDAD)
        .sobre(empresa.valor())
        .con_cambios(cambios)
}

/// Crear: antes no había nada; después, lo que se guardó.
pub(crate) fn al_crear(autor: &Autor, fila: &Fila) -> Result<EventoAuditoria, ErrorAlmacen> {
    let despues = json!({
        "nombre": fila.nombre, "slug": fila.slug, "ruc": fila.ruc,
        "zona_horaria": fila.zona_horaria, "estado": fila.estado,
    });
    let cambios = Cambios::nuevo(Value::Null, despues).map_err(interno)?;
    Ok(evento(autor, EmpresaId::desde(fila.id), "crear", cambios))
}

impl Cambio {
    /// Editar: solo el nombre, el RUC y la zona horaria que de verdad cambiaron, con [`Cambios::diferencias`]. `None` si
    /// no cambió ninguno (se pidió lo mismo que ya había): la edición sube la versión, pero no hay nada que anotar.
    pub(crate) fn al_editar(&self, autor: &Autor) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
        let f = &self.ahora;
        let cambios = Cambios::diferencias([
            ("nombre", json!(self.antes_nombre), json!(f.nombre)),
            ("ruc", json!(self.antes_ruc), json!(f.ruc)),
            (
                "zona_horaria",
                json!(self.antes_zona_horaria),
                json!(f.zona_horaria),
            ),
        ])
        .map_err(interno)?;
        if cambios.es_vacio() {
            return Ok(None);
        }
        Ok(Some(evento(autor, EmpresaId::desde(f.id), "editar", cambios)))
    }

    /// Suspender o activar: el estado de antes y el de ahora. `None` si ya estaba en ese estado: no cambió nada, no se
    /// anota nada.
    pub(crate) fn al_cambiar_estado(&self, autor: &Autor) -> Result<Option<EventoAuditoria>, ErrorAlmacen> {
        let f = &self.ahora;
        if self.antes_estado == f.estado {
            return Ok(None);
        }
        let accion = if f.estado == "suspendida" {
            "suspender"
        } else {
            "activar"
        };
        let cambios =
            Cambios::diferencias([("estado", json!(self.antes_estado), json!(f.estado))]).map_err(interno)?;
        Ok(Some(evento(autor, EmpresaId::desde(f.id), accion, cambios)))
    }
}

/// Inserta el evento en la transacción en curso, que ya está fijada a su empresa.
pub(crate) async fn anotar(
    transaccion: &mut PgConnection,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    plataforma::auditoria::insertar(transaccion, SQL_INSERTAR, evento).await
}
