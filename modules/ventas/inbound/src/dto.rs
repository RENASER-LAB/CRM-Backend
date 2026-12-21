//! Lo que entra y sale por HTTP, separado de los tipos del caso de uso (ARCH-03). Los montos viajan en céntimos (enteros) con su
//! moneda («PEN» o «USD»); las fechas, en RFC 3339; las personas y marcas, como ids (sus nombres viven en otros módulos).

use kernel::{MarcaId, UsuarioId};
use plataforma::http::ErrorHttp;
use serde::{Deserialize, Deserializer, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_application::{
    CambiosProducto, DatosEnlace, DatosEnlaceDePagina, DatosProducto, DatosReembolso, EnlaceVista,
    MontoDelEnlace, PagoVista, ProductoVista, ReembolsoVista, Revision,
};

/// Distingue «el campo no vino» (`None`) de «vino `null`» (`Some(None)`): dejar a un producto sin responsable es un cambio.
fn presente<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}

/// Cuerpo de `POST …/productos`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrearProductoDto {
    marca_id: Uuid,
    responsable_id: Option<Uuid>,
    nombre: String,
    tipo: String,
    precio_centimos: i64,
    moneda: String,
}

impl From<CrearProductoDto> for DatosProducto {
    /// Pasa el cuerpo a la orden del caso de uso, que valida su contenido; la usa el handler `crear_producto`.
    fn from(d: CrearProductoDto) -> Self {
        Self {
            marca_id: MarcaId::desde(d.marca_id),
            responsable_id: d.responsable_id.map(UsuarioId::desde),
            nombre: d.nombre,
            tipo: d.tipo,
            precio_centimos: d.precio_centimos,
            moneda: d.moneda,
        }
    }
}

/// Cuerpo de `PATCH …/productos/{p}`: solo lo que viene cambia. `responsable_id: null` lo deja sin responsable; `estado` avanza
/// borrador → a_la_venta → cerrado.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CambiarProductoDto {
    nombre: Option<String>,
    precio_centimos: Option<i64>,
    #[serde(default, deserialize_with = "presente")]
    responsable_id: Option<Option<Uuid>>,
    estado: Option<String>,
}

impl CambiarProductoDto {
    /// El estado pedido, si viene; lo aplica el handler `cambiar_producto` después de los demás cambios.
    pub fn estado(&self) -> Option<&str> {
        self.estado.as_deref()
    }

    /// ¿Trae algún cambio aparte del estado?
    pub fn trae_cambios(&self) -> bool {
        self.nombre.is_some() || self.precio_centimos.is_some() || self.responsable_id.is_some()
    }

    /// Los cambios de datos (sin el estado) como orden del caso de uso.
    pub fn cambios(&self) -> CambiosProducto {
        CambiosProducto {
            nombre: self.nombre.clone(),
            precio_centimos: self.precio_centimos,
            responsable_id: self.responsable_id.map(|r| r.map(UsuarioId::desde)),
        }
    }
}

/// Cuerpo de `POST …/pedidos/{p}/enlaces`: `tipo` es `total`, `saldo` u `otro` (con `monto_centimos`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrarEnlaceDto {
    tipo: String,
    monto_centimos: Option<i64>,
    /// La dirección de un enlace hecho fuera. Sin ella se crea uno a la página de pago del CRM.
    url: Option<String>,
    #[serde(default)]
    enviado: bool,
    #[serde(default, with = "time::serde::rfc3339::option")]
    vence_en: Option<OffsetDateTime>,
}

/// Qué enlace pide el cuerpo de `POST …/pedidos/{p}/enlaces`.
pub enum OrdenDeEnlace {
    Anotar(DatosEnlace),
    DePagina(DatosEnlaceDePagina),
}

impl RegistrarEnlaceDto {
    /// Pasa el cuerpo a la orden del caso de uso: con `url`, anotar un enlace hecho fuera; sin ella, crear el de la página de pago,
    /// que vence con la inscripción (por eso no acepta `vence_en`).
    pub fn a_orden(self) -> Result<OrdenDeEnlace, ErrorHttp> {
        let monto = self.monto().ok_or_else(|| {
            ErrorHttp::dato_invalido(
                "tipo",
                "Usa «total», «saldo» (sin monto) u «otro» (con monto_centimos).",
            )
        })?;
        match self.url {
            Some(url) => Ok(OrdenDeEnlace::Anotar(DatosEnlace {
                monto,
                url,
                enviado: self.enviado,
                vence_en: self.vence_en,
            })),
            None if self.vence_en.is_some() => Err(ErrorHttp::dato_invalido(
                "vence_en",
                "El enlace a la página de pago vence con el límite de pago de la inscripción: no lo mandes.",
            )),
            None => Ok(OrdenDeEnlace::DePagina(DatosEnlaceDePagina {
                monto,
                enviado: self.enviado,
            })),
        }
    }

    /// De cuánto es el enlace; un `tipo` raro o un `otro` sin monto es `None`.
    fn monto(&self) -> Option<MontoDelEnlace> {
        Some(match (self.tipo.as_str(), self.monto_centimos) {
            ("total", None) => MontoDelEnlace::Total,
            ("saldo", None) => MontoDelEnlace::Saldo,
            ("otro", Some(c)) => MontoDelEnlace::Otro(c),
            _ => return None,
        })
    }
}

/// La query de `POST …/pedidos/{p}/pagos` (el cuerpo es la imagen de la captura): la vía, el monto y el número de operación.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PagoConCapturaQuery {
    pub via: String,
    pub monto_centimos: i64,
    pub operacion: Option<String>,
}

/// Cuerpo de `POST …/pagos/{p}/revision`: `aprobar` o `rechazar`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevisarPagoDto {
    decision: String,
}

impl RevisarPagoDto {
    /// La decisión como el caso de uso la entiende; otra palabra es `None`.
    pub fn revision(&self) -> Option<Revision> {
        match self.decision.as_str() {
            "aprobar" => Some(Revision::Aprobar),
            "rechazar" => Some(Revision::Rechazar),
            _ => None,
        }
    }
}

/// Cuerpo de `POST …/pagos/{p}/reembolsos`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrarReembolsoDto {
    monto_centimos: i64,
    motivo: String,
}

impl From<RegistrarReembolsoDto> for DatosReembolso {
    /// Pasa el cuerpo a la orden del caso de uso, que valida su contenido; la usa el handler `registrar_reembolso`.
    fn from(d: RegistrarReembolsoDto) -> Self {
        Self {
            monto_centimos: d.monto_centimos,
            motivo: d.motivo,
        }
    }
}

/// Un producto en la respuesta.
#[derive(Serialize)]
pub struct ProductoDto {
    id: Uuid,
    marca_id: Uuid,
    responsable_id: Option<Uuid>,
    nombre: String,
    tipo: &'static str,
    precio_centimos: i64,
    moneda: &'static str,
    estado: &'static str,
}

impl From<ProductoVista> for ProductoDto {
    /// Pasa la vista al DTO; la usan los handlers de productos.
    fn from(p: ProductoVista) -> Self {
        Self {
            id: p.id.valor(),
            marca_id: p.marca_id.valor(),
            responsable_id: p.responsable_id.map(UsuarioId::valor),
            nombre: p.nombre,
            tipo: p.tipo,
            precio_centimos: p.precio_centimos,
            moneda: p.moneda,
            estado: p.estado,
        }
    }
}

/// La lista de productos de `GET …/productos`.
#[derive(Serialize)]
pub struct ListaProductosDto {
    productos: Vec<ProductoDto>,
}

impl From<Vec<ProductoVista>> for ListaProductosDto {
    /// Pasa la lista de vistas al DTO.
    fn from(v: Vec<ProductoVista>) -> Self {
        Self {
            productos: v.into_iter().map(Into::into).collect(),
        }
    }
}

/// Un enlace de pago en la respuesta.
#[derive(Serialize)]
pub struct EnlaceDto {
    id: Uuid,
    monto_centimos: i64,
    url: String,
}

impl From<EnlaceVista> for EnlaceDto {
    /// Pasa la vista al DTO.
    fn from(e: EnlaceVista) -> Self {
        Self {
            id: e.id.valor(),
            monto_centimos: e.monto_centimos,
            url: e.url,
        }
    }
}

/// Un pago en la respuesta, con si el pedido quedó confirmado por esta revisión.
#[derive(Serialize)]
pub struct PagoDto {
    id: Uuid,
    via: &'static str,
    monto_centimos: i64,
    estado: &'static str,
    pedido_confirmado: bool,
    #[serde(with = "time::serde::rfc3339")]
    recibido_en: OffsetDateTime,
}

impl From<PagoVista> for PagoDto {
    /// Pasa la vista al DTO.
    fn from(p: PagoVista) -> Self {
        Self {
            id: p.id.valor(),
            via: p.via,
            monto_centimos: p.monto_centimos,
            estado: p.estado,
            pedido_confirmado: p.pedido_confirmado,
            recibido_en: p.recibido_en,
        }
    }
}

/// Cuerpo de `POST …/reembolsos/{r}/rechazo`: por qué se rechaza (obligatorio, hasta 500 caracteres; lo valida el dominio).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RechazarReembolsoDto {
    pub motivo: String,
}

/// Un reembolso en la respuesta.
#[derive(Serialize)]
pub struct ReembolsoDto {
    id: Uuid,
    pago_id: Uuid,
    monto_centimos: i64,
    aprobado: bool,
    rechazado: bool,
}

impl From<ReembolsoVista> for ReembolsoDto {
    /// Pasa la vista al DTO.
    fn from(r: ReembolsoVista) -> Self {
        Self {
            id: r.id.valor(),
            pago_id: r.pago_id.valor(),
            monto_centimos: r.monto_centimos,
            aprobado: r.aprobado,
            rechazado: r.rechazado,
        }
    }
}
