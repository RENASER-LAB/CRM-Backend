//! Los cuerpos de anuncios en JSON: lo que entra (sin campos desconocidos) y lo que sale (nunca `secreto_ref`).

use anuncios_api::RecursoId;
use anuncios_application::{DatosCuenta, PedidoCambioCuenta, PedidoRecurso, VistaCuenta, VistaRecurso};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

/// `POST …/anuncios/cuentas`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CrearCuentaDto {
    plataforma: String,
    nombre: String,
    id_externo: String,
    #[serde(default)]
    pixel_recurso_id: Option<Uuid>,
}

impl From<CrearCuentaDto> for DatosCuenta {
    fn from(d: CrearCuentaDto) -> Self {
        Self {
            plataforma: d.plataforma,
            nombre: d.nombre,
            id_externo: d.id_externo,
            pixel_recurso_id: d.pixel_recurso_id.map(RecursoId::desde),
        }
    }
}

/// Lee un campo que puede faltar (queda igual) o venir en `null` (se quita).
fn presente<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::<Uuid>::deserialize(d).map(Some)
}

/// `PATCH …/anuncios/cuentas/{a}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CambiarCuentaDto {
    #[serde(default)]
    nombre: Option<String>,
    /// `conectada` o `desconectada`.
    #[serde(default)]
    estado: Option<String>,
    #[serde(default, deserialize_with = "presente")]
    pixel_recurso_id: Option<Option<Uuid>>,
}

impl CambiarCuentaDto {
    /// El pedido, o el campo inválido.
    pub(crate) fn a_pedido(self) -> Result<PedidoCambioCuenta, &'static str> {
        let conectada = match self.estado.as_deref() {
            None => None,
            Some("conectada") => Some(true),
            Some("desconectada") => Some(false),
            Some(_) => return Err("estado"),
        };
        Ok(PedidoCambioCuenta {
            nombre: self.nombre,
            conectada,
            pixel: self.pixel_recurso_id.map(|p| p.map(RecursoId::desde)),
        })
    }
}

/// `POST …/marcas/{m}/recursos` (en B1, `pixel_meta` o `texto`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CrearRecursoDto {
    tipo: String,
    nombre: String,
    texto: String,
    #[serde(default)]
    detalle: Option<String>,
    #[serde(default)]
    tiene_permiso: Option<bool>,
}

impl From<CrearRecursoDto> for PedidoRecurso {
    fn from(d: CrearRecursoDto) -> Self {
        Self {
            tipo: d.tipo,
            nombre: d.nombre,
            texto: d.texto,
            detalle: d.detalle,
            aprobado: d.tiene_permiso.unwrap_or(false),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct CuentaRespuesta {
    id: Uuid,
    plataforma: String,
    nombre: String,
    id_externo: String,
    estado: String,
    pixel_recurso_id: Option<Uuid>,
}

impl From<VistaCuenta> for CuentaRespuesta {
    fn from(v: VistaCuenta) -> Self {
        Self {
            id: v.id.valor(),
            plataforma: v.plataforma,
            nombre: v.nombre,
            id_externo: v.id_externo,
            estado: v.estado,
            pixel_recurso_id: v.pixel_recurso_id.map(RecursoId::valor),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct RecursoRespuesta {
    id: Uuid,
    marca_id: Option<Uuid>,
    tipo: String,
    nombre: String,
    texto: Option<String>,
    detalle: Option<String>,
    tiene_permiso: bool,
    padre_id: Option<Uuid>,
    tiene_archivo: bool,
}

impl From<VistaRecurso> for RecursoRespuesta {
    fn from(v: VistaRecurso) -> Self {
        Self {
            id: v.id.valor(),
            marca_id: v.marca_id.map(|m| m.valor()),
            tipo: v.tipo,
            nombre: v.nombre,
            texto: v.texto,
            detalle: v.detalle,
            tiene_permiso: v.tiene_permiso,
            padre_id: v.padre_id.map(|id| id.valor()),
            tiene_archivo: v.tiene_archivo,
        }
    }
}

/// Una lista: `{"datos": […]}`.
#[derive(Serialize)]
pub(crate) struct Lista<T> {
    pub(crate) datos: Vec<T>,
}
