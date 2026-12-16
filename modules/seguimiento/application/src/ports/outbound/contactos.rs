//! Puertos de salida hacia el módulo de contactos, sin depender de él (DIP y ARCH-04): buscar o crear por teléfono (lo usan
//! los comandos) y leer el nombre y los datos de varios contactos (lo usan las consultas). Los implementa un adaptador sobre
//! `contactos-api`.

use crate::vista::ContactoVista;
use kernel::{ContactoId, EmpresaId, ErrorAlmacen};
use std::future::Future;
use std::net::IpAddr;

/// Por qué no se pudo buscar o crear el contacto.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorContacto {
    /// El teléfono no es un E.164: el cliente tiene que corregirlo.
    #[error("el teléfono no es un número E.164")]
    TelefonoInvalido,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Buscar o crear a la persona por su teléfono (un comando de otro módulo).
pub trait ResolverContacto: Send + Sync {
    /// El contacto de la empresa con ese teléfono; si no hay, lo crea. Es idempotente: el mismo teléfono dos veces, también a
    /// la vez, es el mismo contacto.
    fn buscar_o_crear_por_telefono(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> impl Future<Output = Result<ContactoVista, ErrorContacto>> + Send;
}

/// Leer los datos de varios contactos de una empresa (una consulta de otro módulo).
pub trait LeerContactos: Send + Sync {
    /// Los contactos pedidos que existen en esa empresa (sin repetir y en cualquier orden). Un id que no existe no sale.
    fn resumenes(
        &self,
        empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> impl Future<Output = Result<Vec<ContactoVista>, ErrorAlmacen>> + Send;
}

/// Lo que la persona aceptó y dejó al registrarse, para que contactos lo guarde como prueba de su consentimiento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AceptacionParaContactos {
    pub nombre: String,
    pub correo: Option<String>,
    pub version: String,
    pub texto: String,
    pub ip: Option<IpAddr>,
}

/// Por qué contactos no pudo guardar la aceptación.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAceptarContacto {
    /// El contacto retiró su consentimiento de promociones por WhatsApp.
    #[error("el contacto retiró su consentimiento")]
    Retirado,
    #[error("dato inválido: {0}")]
    DatoInvalido(&'static str),
    #[error("el contacto no existe en la empresa")]
    NoExiste,
    #[error("la empresa no existe")]
    EmpresaNoExiste,
    #[error("la empresa está suspendida")]
    EmpresaSuspendida,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Registrar en contactos que la persona aceptó recibir mensajes (un comando de otro módulo).
pub trait AceptarEnContactos: Send + Sync {
    /// Guarda la aceptación con su prueba (versión, texto, IP), rellena el nombre si estaba vacío y suma el correo si es libre; si
    /// el contacto había retirado su consentimiento, [`ErrorAceptarContacto::Retirado`] sin guardar nada.
    fn aceptar_desde_landing(
        &self,
        empresa: EmpresaId,
        contacto: ContactoId,
        aceptacion: AceptacionParaContactos,
    ) -> impl Future<Output = Result<(), ErrorAceptarContacto>> + Send;
}
