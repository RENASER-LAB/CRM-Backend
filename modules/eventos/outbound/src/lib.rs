//! Adaptadores de salida de eventos: PostgreSQL con seguridad por fila (esquema `eventos`), uno por lado (`escritura` para los
//! comandos y `lectura` para las consultas, sobre el mismo `PgPool`), el reloj del sistema y la consulta al módulo de empresas por
//! su API pública. Lo que cruza con ventas (crear el producto y el pedido) corre dentro de la MISMA transacción por
//! [`VentasEnTransaccion`]; lo que ventas necesita de eventos (confirmar una inscripción al aprobar un pago, la separación de un
//! pedido) son funciones sobre la conexión de ese cambio (`enganche`). El trabajo que vence ofertas busca en todas las empresas
//! con [`OfertasVencidasPg`] (solo lectura de la lista de espera). Solo tablas del diseño: nada de colas ni contadores.

mod auditoria;
mod empresas;
mod enganche;
mod escritura;
mod espera;
mod filas;
mod inscripciones;
mod lectura;
mod lectura_inscritos;
mod otros_modulos;
mod recordatorios;
mod reloj;
mod vencidas;
mod ventas;

pub use empresas::EmpresasPorApi;
pub use enganche::{
    cancelar_inscripciones_de_items, confirmar_inscripciones_de_items, limite_de_pago_de_items,
    separacion_de_items,
};
pub use escritura::EscrituraEventosPg;
pub use lectura::LecturaEventosPg;
pub use otros_modulos::{ContactosPorApi, MarcasVisiblesDeUsuarios, SinPlantillasAsignadas, VentasPorApi};
pub use reloj::RelojDelSistema;
pub use vencidas::OfertasVencidasPg;
pub use ventas::{CambioDeProducto, VentasEnTransaccion};

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, usuarios, contactos, archivos, conversaciones, seguimiento y
/// ventas, porque sus tablas apuntan a `empresas.empresas`, `contactos.contactos`, `seguimiento.leads`, `ventas.productos`,
/// `ventas.pedido_items`, `conversaciones.plantillas` y `conversaciones.mensajes`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "eventos";
