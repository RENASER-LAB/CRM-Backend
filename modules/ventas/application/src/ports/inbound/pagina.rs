//! Puertos de entrada de la página de pago (spec 029): el equipo crea el enlace y quien lo abre la ve y sube su captura, sin sesión. El código hace de llave: uno mal
//! escrito y uno que no existe responden lo mismo.

use super::MontoDelEnlace;
use crate::use_cases::ErrorServicioVentas;
use crate::vista::{CapturaVista, EnlaceVista, PaginaVista};
use kernel::{Actor, EmpresaId};
use std::future::Future;
use ventas_api::PedidoId;

/// La captura que sube la persona desde la página. No pide el número de operación: ya se lee en la imagen, y aceptarlo de un
/// anónimo le dejaría averiguar u ocupar los números de la empresa.
#[derive(Debug, Clone)]
pub struct CapturaDePagina {
    pub medio: String,
    /// Cuánto dice que pagó; sin él, lo que la página le cobraba. Una persona del equipo lo compara con la imagen.
    pub monto_centimos: Option<i64>,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Ver la página de pago de un enlace.
pub trait PaginaPublica: Send + Sync {
    /// Qué se cobra y cómo se puede pagar ahora.
    fn ver(&self, codigo: &str) -> impl Future<Output = Result<PaginaVista, ErrorServicioVentas>> + Send;
    /// La imagen del QR de Yape, solo mientras se puede pagar con Yape en esta página.
    fn qr(&self, codigo: &str) -> impl Future<Output = Result<CapturaVista, ErrorServicioVentas>> + Send;
}

/// Recibir la captura de quien pagó por su cuenta.
pub trait CapturaPublica: Send + Sync {
    /// Registra la captura como un pago por revisar.
    fn subir_captura(
        &self,
        codigo: &str,
        captura: CapturaDePagina,
    ) -> impl Future<Output = Result<(), ErrorServicioVentas>> + Send;
}

/// Crear el enlace a la página de pago de un pedido.
#[derive(Debug, Clone, Copy)]
pub struct DatosEnlaceDePagina {
    pub monto: MontoDelEnlace,
    /// Si se le manda ya a la persona: guarda la hora de ahora en `enviado_en`.
    pub enviado: bool,
}

/// Lo que hace el equipo con la página de pago.
pub trait EnlacesDePagina: Send + Sync {
    /// Crea el enlace, que dura hasta el límite de pago de la inscripción (`inscripciones:manejar`).
    fn crear_enlace_de_pagina(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        pedido: PedidoId,
        datos: DatosEnlaceDePagina,
    ) -> impl Future<Output = Result<EnlaceVista, ErrorServicioVentas>> + Send;
}
