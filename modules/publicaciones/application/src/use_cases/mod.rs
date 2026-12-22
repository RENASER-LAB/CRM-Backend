//! Casos de uso del agente de publicaciones. `pedir_publicacion` (lo hace una persona del equipo) deja un pedido en la cola;
//! `procesar_siguiente` (lo llama el trabajador) lo toma y `producir` lo convierte en una publicación por aprobar con el
//! arnés del agente: el modelo solo devuelve texto o imágenes; el código verifica, decide y guarda (plan §7).

mod avisos;
mod borrador;
mod carrusel;
mod carrusel_plantillas;
mod consultas;
mod control;
mod entrada;
mod entrega;
mod error;
mod flyer;
mod imagen;
mod investigacion;
mod marcas_del_actor;
mod pedido;
mod plantilla;
mod post;
mod procesar;
mod productor;
mod puerto_pedir;
mod salida;
mod salidas;
mod sesion;
mod topes;

pub use consultas::{ServicioConsultasPedidos, ServicioConsultasPublicaciones};
pub use entrada::{DatosEvento, EntradaTrabajo, VERSION_ENTRADA};
pub use error::{ErrorPedido, ErrorProducir, Tope};
pub use imagen::ServicioImagenes;
pub use pedido::{PLATAFORMA_POR_DEFECTO, PedidoPublicacion, PedirPublicacion};
pub use procesar::{Procesador, ResultadoProcesar, TOPE_DE_ESPERAS_POR_DEFECTO};
pub use productor::{Producida, ProducirPublicacion, Productor, Puertos};
pub use topes::{Presupuesto, Topes};

pub use salida::{
    AlmacenSalida, ConfigPublicador, DIAS_DE_MEDICION, MAX_DESTINOS, ModoPublicacion, Publicador,
    ResultadoPublicar, ServicioConsultasSalida, ServicioSalida, motivo_en_palabras,
};
