//! Consulta y comando al módulo de contactos por su API pública (`contactos-api`), nunca por sus tablas (ARCH-04).

use contactos_api::{BuscarOCrearContacto, ConsultaContactos, ContactoResumen, ErrorBuscarOCrear};
use kernel::{ContactoId, EmpresaId, ErrorAlmacen};
use seguimiento_application::ContactoVista;
use seguimiento_application::ports::outbound::{ErrorContacto, LeerContactos, ResolverContacto};
use std::sync::Arc;

/// Implementa los dos puertos de contactos de seguimiento con la API de contactos: el servicio de comandos (`B`) busca o crea
/// por teléfono y el de consultas (`Q`) lee los resúmenes. `apps/api` les pasa los servicios de contactos.
pub struct ContactosPorApi<B, Q>(pub Arc<B>, pub Arc<Q>);

/// Copia el resumen público de contactos a lo que muestra seguimiento.
fn a_vista(r: ContactoResumen) -> ContactoVista {
    ContactoVista {
        id: r.id,
        nombre: r.nombre,
        telefono: r.telefono,
        correo: r.correo,
    }
}

impl<B: BuscarOCrearContacto, Q: ConsultaContactos> ResolverContacto for ContactosPorApi<B, Q> {
    /// Pide con [`BuscarOCrearContacto::buscar_o_crear_por_telefono`], que es idempotente, y traduce sus errores a los de
    /// seguimiento.
    async fn buscar_o_crear_por_telefono(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> Result<ContactoVista, ErrorContacto> {
        match self.0.buscar_o_crear_por_telefono(empresa, telefono).await {
            Ok(b) => Ok(a_vista(b.contacto)),
            Err(ErrorBuscarOCrear::TelefonoInvalido) => Err(ErrorContacto::TelefonoInvalido),
            Err(ErrorBuscarOCrear::EmpresaNoExiste) => Err(ErrorContacto::EmpresaNoExiste),
            Err(ErrorBuscarOCrear::EmpresaSuspendida) => Err(ErrorContacto::EmpresaSuspendida),
            Err(ErrorBuscarOCrear::Almacen(a)) => Err(ErrorContacto::Almacen(a)),
        }
    }
}

impl<B: BuscarOCrearContacto, Q: ConsultaContactos> LeerContactos for ContactosPorApi<B, Q> {
    /// Lee de a un contacto con [`ConsultaContactos::resumen`] (la API de contactos todavía no lee por lotes: pregunta 6 de la
    /// spec 018). Los ids que no existen en la empresa no salen.
    async fn resumenes(
        &self,
        empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> Result<Vec<ContactoVista>, ErrorAlmacen> {
        let mut vistas = Vec::with_capacity(ids.len());
        for id in ids {
            if let Some(r) = self.1.resumen(empresa, *id).await? {
                vistas.push(a_vista(r));
            }
        }
        Ok(vistas)
    }
}
