//! Puertos de salida de eventos, partidos por lado y por intención (ISP). `escritura` es de los comandos y `lectura` de las
//! consultas (una consulta nunca usa uno de `escritura`); `comunes`, `contactos`, `ventas` y `plantillas` los usan los dos
//! lados; `vencidas` es solo del trabajo que vence las ofertas. Los implementa `eventos-outbound`; en las pruebas, un doble
//! en memoria con el mismo contrato (LSP). Todo se puede resolver con las 6 tablas del diseño de eventos más `auditoria`, y
//! con la API pública de los otros módulos.

mod comunes;
mod contactos;
mod escritura;
mod lectura;
mod plantillas;
mod vencidas;
mod ventas;

pub use comunes::{ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles, Reloj};
pub use contactos::{ContactoLeido, LeerContactos};
pub use escritura::{
    CambioEvento, CargarInscripcion, CargarRecordatorio, ErrorGuardar, EventoAntes, EventoCreado,
    GuardarEspera, GuardarEvento, GuardarInscripcion, GuardarRecordatorio, InscripcionCargada,
    InscripcionHecha, NuevaInscripcionPedida, NuevoEvento, NuevoProducto, OfertaHecha,
    RecordatorioAProgramar, RecordatorioCargado, RecordatorioReprogramado,
};
pub use lectura::{
    AsistenteLeido, ContadorLeido, EmbudoLeido, EsperaLeida, EventoLeido, FechaLeida, InscritoDeProducto,
    InscritoLeido, LeerEspera, LeerEventos, LeerInscritos, Periodo, RecordatorioLeido, ResumenLeido,
};
pub use plantillas::ResolverPlantillas;
pub use vencidas::{BuscarOfertasVencidas, FechaConOfertaVencida};
pub use ventas::{
    CobroLeido, CompraPosterior, DevolucionLeida, ExcepcionLeida, LeerCobros, LeerCompras, LeerDevoluciones,
    LeerProductos, Moneda, PagoLeido, PreguntaDeCobro, ProductoLeido,
};
