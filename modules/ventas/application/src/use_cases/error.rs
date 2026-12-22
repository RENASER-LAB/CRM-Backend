//! El error que comparten los casos de uso de ventas.

use crate::ports::outbound::{ErrorCaptura, ErrorGuardar};
use kernel::ErrorAlmacen;
use ventas_api::ErrorVentasApi;
use ventas_domain::ErrorVentas;

/// Por qué falló un caso de uso de ventas.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorServicioVentas {
    /// Una regla del dominio dijo que no (monto, moneda, transición, reembolso): reintentar no lo arregla.
    #[error(transparent)]
    Dominio(#[from] ErrorVentas),
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    /// El producto, pedido, pago o reembolso no existe en la empresa (uno de otra empresa tampoco existe aquí).
    #[error("{0} no existe")]
    NoExiste(&'static str),
    /// Esa operación externa (`via` + número de operación) ya estaba registrada.
    #[error("esa operación ya se registró")]
    OperacionRepetida,
    /// Otra persona lo cambió desde que se leyó.
    #[error("{0} cambió mientras tanto")]
    CambioAjeno(&'static str),
    /// Alguien de ese pedido ya ingresó a su evento: no se anula hasta deshacer su llegada.
    #[error("alguien de ese pedido ya ingresó")]
    YaIngreso,
    /// Una persona, marca, contacto, oportunidad o archivo que no es de la empresa.
    #[error("{0} no es de la empresa")]
    ReferenciaInvalida(&'static str),
    #[error("el actor no tiene permiso")]
    SinPermiso,
    /// Quien pide no es una persona del equipo de la empresa y la acción necesita dejar quién la hizo.
    #[error("hace falta una persona del equipo de la empresa")]
    SinPersona,
    /// El servicio arrancó sin dónde guardar archivos: las capturas de pago no se pueden subir ni ver (503).
    #[error("las capturas de pago no están disponibles")]
    CapturasNoDisponibles,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl From<ErrorGuardar> for ErrorServicioVentas {
    /// Pasa el error del almacén a uno del caso de uso. Lo usan todos los comandos con `?`.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::NoExiste(que) => Self::NoExiste(que),
            ErrorGuardar::Dominio(d) => Self::Dominio(d),
            ErrorGuardar::OperacionRepetida => Self::OperacionRepetida,
            ErrorGuardar::CambioAjeno(que) => Self::CambioAjeno(que),
            ErrorGuardar::YaIngreso => Self::YaIngreso,
            ErrorGuardar::ReferenciaInvalida(que) => Self::ReferenciaInvalida(que),
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<ErrorServicioVentas> for ErrorVentasApi {
    /// Pasa el error del caso de uso al de la API pública: las reglas del dominio son datos inválidos.
    fn from(e: ErrorServicioVentas) -> Self {
        match e {
            ErrorServicioVentas::Dominio(ErrorVentas::Dato { campo, motivo }) => Self::DatoInvalido {
                campo: campo.into(),
                motivo: motivo.into(),
            },
            ErrorServicioVentas::Dominio(d) => Self::DatoInvalido {
                campo: "ventas".into(),
                motivo: d.to_string(),
            },
            ErrorServicioVentas::EmpresaNoExiste => Self::EmpresaNoExiste,
            ErrorServicioVentas::EmpresaSuspendida => Self::EmpresaSuspendida,
            ErrorServicioVentas::NoExiste(que) | ErrorServicioVentas::ReferenciaInvalida(que) => {
                Self::NoExiste(que)
            }
            ErrorServicioVentas::CambioAjeno(que) => Self::Conflicto(que),
            ErrorServicioVentas::Almacen(a) => Self::Almacen(a),
            otro => Self::DatoInvalido {
                campo: "ventas".into(),
                motivo: otro.to_string(),
            },
        }
    }
}

impl From<ErrorCaptura> for ErrorServicioVentas {
    /// Pasa el error del almacén de capturas al del caso de uso: sin almacén es «no disponible»; un archivo que el almacén
    /// rechaza es un dato inválido de la captura.
    fn from(e: ErrorCaptura) -> Self {
        match e {
            ErrorCaptura::SinAlmacen => Self::CapturasNoDisponibles,
            ErrorCaptura::Invalida(_) => {
                Self::Dominio(ErrorVentas::dato("captura", "el archivo no es válido"))
            }
            ErrorCaptura::Almacen(a) => Self::Almacen(a),
        }
    }
}
