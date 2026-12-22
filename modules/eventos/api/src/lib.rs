//! Contrato público del módulo de eventos: los ids que otros módulos (ventas, seguimiento) usan para hablar de eventos e
//! inscripciones sin conocer su dominio. Los ids son tipos propios sobre un `Uuid` para que el compilador no deje confundir
//! uno con otro. El receptor de campañas usa InscribirDesdeLanding.

use kernel::{ContactoId, EmpresaId, ErrorAlmacen, MarcaId};
use std::future::Future;
use uuid::Uuid;

/// Declara un id con tipo propio sobre un `Uuid` (misma forma que `kernel::id!`, que es privada de `kernel`).
macro_rules! id {
    ($nombre:ident, $que:literal) => {
        #[doc = concat!("Id de ", $que, ". Lo genera la base con `uuidv7()`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $nombre(Uuid);

        impl $nombre {
            /// Envuelve un `Uuid` que ya existe (de la base o de la ruta HTTP).
            pub const fn desde(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// Devuelve el `Uuid` de adentro, para guardarlo o enviarlo.
            pub const fn valor(self) -> Uuid {
                self.0
            }
        }
    };
}

id!(
    ProductoId,
    "un producto de ventas; el evento usa el mismo id (`eventos.producto_id`)"
);
id!(FechaEventoId, "una fecha de un evento");
id!(InscripcionId, "una inscripción de un contacto a una fecha");
id!(EsperaId, "una persona en la lista de espera de una fecha");
id!(RecordatorioId, "un recordatorio programado de una fecha");
id!(
    PedidoItemId,
    "un ítem de un pedido de ventas (lo que se cobra por una inscripción)"
);
id!(LeadId, "un lead de seguimiento (`seguimiento.leads`)");
id!(
    PedidoId,
    "un pedido de ventas (el de una inscripción de pago); se usa para sus enlaces y pagos"
);
id!(PagoId, "un pago de ventas (el de una inscripción)");
id!(
    ReembolsoId,
    "una devolución de ventas (la del pago de una inscripción)"
);

/// La campaña fija la empresa, la marca, el producto y la fecha. Seguimiento entrega el contacto y su lead.
#[derive(Debug, Clone, Copy)]
pub struct RegistroDeEvento {
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub producto: ProductoId,
    pub fecha: FechaEventoId,
    pub contacto: ContactoId,
    pub lead: LeadId,
}

/// Solo una inscripción vigente permite encolar la confirmación de la landing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoDeInscripcion {
    Inscrita {
        evento: String,
        fecha: String,
        sede: String,
    },
    SinCupo,
    Cerrada,
}

/// Entrada interna para registros completos y calificados. Repetir el mismo lead y fecha no crea otra compra.
pub trait InscribirDesdeLanding: Send + Sync {
    /// Verifica que la fecha corresponda a la campaña y reserva el cupo en el mismo comando que usa el equipo.
    fn inscribir_desde_landing(
        &self,
        registro: RegistroDeEvento,
    ) -> impl Future<Output = Result<ResultadoDeInscripcion, ErrorAlmacen>> + Send;
}

/// Solo la agenda pública. Se excluye el enlace de ingreso de los inscritos.
pub struct Sesion {
    pub id: Uuid,
    pub inicia_en: time::OffsetDateTime,
    pub termina_en: Option<time::OffsetDateTime>,
    pub modalidad: String,
    pub lugar: Option<String>,
}

pub trait LeerSesiones: Send + Sync {
    /// Fechas vigentes por producto para revalidar las revisiones de una página de campañas.
    fn agendas(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
    ) -> impl Future<Output = Result<Vec<(Uuid, Uuid, time::OffsetDateTime)>, ErrorAlmacen>> + Send;

    /// Agenda del producto, limitada a la fecha elegida cuando la campaña la tiene.
    fn sesiones(
        &self,
        empresa: EmpresaId,
        producto: Uuid,
        fecha: Option<Uuid>,
    ) -> impl Future<Output = Result<Vec<Sesion>, ErrorAlmacen>> + Send;
}
