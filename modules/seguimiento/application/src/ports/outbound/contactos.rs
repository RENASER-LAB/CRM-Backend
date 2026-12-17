//! Puertos de salida hacia el módulo de contactos, sin depender de él (DIP y ARCH-04): buscar o crear por teléfono (lo usan
//! los comandos) y leer el nombre y los datos de varios contactos (lo usan las consultas). Los implementa un adaptador sobre
//! `contactos-api`.

use crate::vista::ContactoVista;
use kernel::{CoberturaConsentimiento, ContactoId, EmpresaId, ErrorAlmacen};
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

/// Lo que la persona aceptó y dejó al registrarse, para que contactos lo guarde como prueba de su consentimiento. Su `Debug` no
/// imprime el nombre, el correo, el texto ni la IP (datos personales o prueba del consentimiento): solo la versión y lo que cubre.
#[derive(Clone, PartialEq, Eq)]
pub struct AceptacionParaContactos {
    pub nombre: String,
    pub correo: Option<String>,
    pub version: String,
    pub texto: String,
    pub ip: Option<IpAddr>,
    /// Lo que cubre esa aceptación (al menos una cobertura): contactos guarda una fila del historial por cada una.
    pub cubre: Vec<CoberturaConsentimiento>,
    /// Si se da, el teléfono tiene que ser de ESE contacto (el del lead que se completa): si no, [`ErrorAceptarContacto::ContactoDistinto`]
    /// y contactos no guarda nada.
    pub contacto_esperado: Option<ContactoId>,
}

impl std::fmt::Debug for AceptacionParaContactos {
    /// Solo la versión del texto y lo que cubre; nunca el nombre, el correo, el texto ni la IP.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AceptacionParaContactos")
            .field("version", &self.version)
            .field("cubre", &self.cubre)
            .finish_non_exhaustive()
    }
}

/// Por qué contactos no pudo guardar la aceptación.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorAceptarContacto {
    #[error("dato inválido: {0}")]
    DatoInvalido(&'static str),
    /// El teléfono es de otro contacto que el esperado.
    #[error("el teléfono es de otro contacto")]
    ContactoDistinto,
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

/// Registrar en contactos que la persona aceptó recibir mensajes (un comando de otro módulo).
pub trait AceptarEnContactos: Send + Sync {
    /// En UNA sola operación de contactos (una transacción): busca o crea el contacto por su teléfono y guarda la aceptación con su
    /// prueba (versión, texto, IP, una fila por cobertura), rellena el nombre si estaba vacío y suma el correo si es libre. Quien se
    /// había dado de baja queda aceptado otra vez. Si algo falla no queda nada, ni el contacto nuevo. Devuelve el id del contacto.
    fn aceptar_desde_landing(
        &self,
        empresa: EmpresaId,
        telefono: &str,
        aceptacion: AceptacionParaContactos,
    ) -> impl Future<Output = Result<ContactoId, ErrorAceptarContacto>> + Send;
}
