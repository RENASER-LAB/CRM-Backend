//! Contrato público del módulo de eventos: los ids que otros módulos (ventas, seguimiento) usan para hablar de eventos e
//! inscripciones sin conocer su dominio. Los ids son tipos propios sobre un `Uuid` para que el compilador no deje confundir
//! uno con otro. Por ahora solo ids; los traits («pago aprobado confirma la inscripción») llegan con T5.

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
