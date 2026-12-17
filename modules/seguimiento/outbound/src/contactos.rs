//! Consulta y comando al módulo de contactos por su API pública (`contactos-api`), nunca por sus tablas (ARCH-04).

use contactos_api::{
    AceptacionDeLanding, BuscarOCrearContacto, ConsultaContactos, ContactoResumen, ErrorAceptacion,
    ErrorBuscarOCrear, ErrorResumenes, MAX_RESUMENES, RegistrarAceptacionDeLanding,
};
use kernel::{ContactoId, EmpresaId, ErrorAlmacen};
use seguimiento_application::ContactoVista;
use seguimiento_application::ports::outbound::{
    AceptacionParaContactos, AceptarEnContactos, ErrorAceptarContacto, ErrorContacto, LeerContactos,
    ResolverContacto,
};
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
    /// Lee con [`ConsultaContactos::resumenes`], que es una sola sentencia por lote de hasta [`MAX_RESUMENES`]; la bandeja trae a
    /// lo más 100 y el kanban a lo más 600, así que el pedido se parte en lotes de ese tamaño. Los ids que no existen en la
    /// empresa no salen.
    async fn resumenes(
        &self,
        empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> Result<Vec<ContactoVista>, ErrorAlmacen> {
        let mut vistas = Vec::with_capacity(ids.len());
        for lote in ids.chunks(MAX_RESUMENES) {
            match self.1.resumenes(empresa, lote).await {
                Ok(resumenes) => vistas.extend(resumenes.into_iter().map(a_vista)),
                Err(ErrorResumenes::Almacen(a)) => return Err(a),
                // No puede pasar: el lote nunca pasa del tope.
                Err(ErrorResumenes::Demasiados) => {
                    return Err(ErrorAlmacen::Interno(
                        "seguimiento: un lote de contactos pasó el tope de contactos-api".into(),
                    ));
                }
            }
        }
        Ok(vistas)
    }
}

impl<B: RegistrarAceptacionDeLanding, Q: Send + Sync> AceptarEnContactos for ContactosPorApi<B, Q> {
    /// Pide con [`RegistrarAceptacionDeLanding::registrar_aceptacion_de_landing`], que busca o crea el contacto y guarda la prueba
    /// del consentimiento, rellena el nombre y suma el correo en una sola transacción de contactos, y traduce sus errores a los
    /// de seguimiento.
    async fn aceptar_desde_landing(
        &self,
        empresa: EmpresaId,
        telefono: &str,
        a: AceptacionParaContactos,
    ) -> Result<ContactoId, ErrorAceptarContacto> {
        let aceptacion = AceptacionDeLanding {
            nombre: Some(a.nombre),
            correo: a.correo,
            version: a.version,
            texto: a.texto,
            ip: a.ip,
            cubre: a.cubre,
            contacto_esperado: a.contacto_esperado,
        };
        match self
            .0
            .registrar_aceptacion_de_landing(empresa, telefono, aceptacion)
            .await
        {
            Ok(contacto) => Ok(contacto),
            Err(ErrorAceptacion::DatoInvalido { campo }) => Err(ErrorAceptarContacto::DatoInvalido(campo)),
            Err(ErrorAceptacion::TelefonoInvalido) => Err(ErrorAceptarContacto::TelefonoInvalido),
            Err(ErrorAceptacion::ContactoDistinto) => Err(ErrorAceptarContacto::ContactoDistinto),
            Err(ErrorAceptacion::EmpresaNoExiste) => Err(ErrorAceptarContacto::EmpresaNoExiste),
            Err(ErrorAceptacion::EmpresaSuspendida) => Err(ErrorAceptarContacto::EmpresaSuspendida),
            Err(ErrorAceptacion::Almacen(a)) => Err(ErrorAceptarContacto::Almacen(a)),
        }
    }
}
