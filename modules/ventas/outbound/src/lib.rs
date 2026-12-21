//! Adaptadores de salida de ventas: PostgreSQL con seguridad por fila (esquema `ventas`), uno por lado (`escritura` para los
//! comandos y `lectura` para las consultas, sobre el mismo `PgPool`), el reloj del sistema y la consulta al módulo de empresas
//! por su API pública. El enganche [`AlCambiarPedido`] deja que otro módulo (eventos) reaccione DENTRO de la transacción de
//! un cambio sin que ventas dependa de él.

/// Las columnas de un producto, con su precio en céntimos, como las lee [`filas::FilaProducto`]. Es una macro (y no una
/// constante con `format!`) para que cada sentencia siga siendo un literal: SQLx no acepta SQL armado en tiempo de ejecución.
macro_rules! columnas_de_producto {
    () => {
        "nombre, tipo, (precio * 100)::bigint AS precio, moneda::text AS moneda, estado, marca_id, responsable_id"
    };
}

mod actualizar;
mod auditoria;
mod cobros;
mod codigos;
mod empresas;
mod en_transaccion;
mod enganche;
mod escritura;
mod filas;
mod lectura;
mod otros_modulos;
mod pagina;
mod pedidos;
mod reloj;

pub use cobros::{CobrosDeIntegraciones, NombresDeMarcas, anotar_cobro_en, cobro_a_dominio, cobro_a_guardar};
pub use codigos::PaginasDelFrontend;
pub use empresas::EmpresasPorApi;
pub use en_transaccion::{
    anular_pedido_del_item_en, cambiar_producto_en, crear_pedido_en, crear_producto_de_evento_en,
};
pub use enganche::{AlCambiarPedido, CambioDePedido, ItemDelPedido, SinEnganche, TipoDeCambio};
pub use escritura::EscrituraVentasPg;
pub use lectura::LecturaVentasPg;
pub use otros_modulos::{CapturasEnArchivos, MarcasVisiblesDeUsuarios};
pub use reloj::RelojDelSistema;

use sqlx::migrate::Migrator;

/// Las migraciones del módulo. Corren después de las de empresas, usuarios, contactos, archivos y seguimiento, porque sus tablas
/// apuntan a `empresas.empresas`, `empresas.marcas`, `usuarios.membresias`, `contactos.contactos`, `archivos.archivos` y
/// `seguimiento.oportunidades`.
pub fn migraciones() -> Migrator {
    sqlx::migrate!("./migrations")
}

/// Esquema propio del módulo (ARCH-04).
pub const ESQUEMA: &str = "ventas";
