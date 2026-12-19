//! Casos de uso de campañas (spec 024, B1): campañas, su landing y cuestionario, los seis pasos, la marca de prueba, publicar y
//! terminar (comandos); verlas y listarlas (consultas); y lo público: servir la página aprobada y lo que pide el receptor de
//! registro ([`campanas_api::RegistroEnCampanas`]). El permiso lo decide [`acceso`]; los puertos están en [`ports`].

mod acceso;
/// Tope del ZIP de una página según la 024 §7.
pub const MAX_ZIP: usize = 30 * 1024 * 1024;
pub mod ports;
mod use_cases;

pub use ports::{
    ArchivosDePagina, CambioGuardado, Comprobacion, ConsultaEmpresa, CuentaDeCampana, DatosLanding, Entorno,
    ErrorArchivo, ErrorGuardar, EstadoEmpresa, FiltroCampanas, GuardarCampanas, LeerAnuncios, LeerCampanas,
    LeerMarcasVisibles, LeerProductos, NuevaCampana, PasoCompletado, PixelDeCampana, VistaCampana,
    VistaLanding,
};
pub use use_cases::comandos::{
    CambioDeCampana, ComandosCampanas, ControlDeLanding, DatosNuevaCampana, EnlaceDePrueba, MAX_PAGINA,
    PedidoConsentimiento, PedidoLanding, PedidoPregunta, PuertosComandos, ServicioComandosCampanas,
};
pub use use_cases::consultas::{ConsultasCampanas, Ficha, ResumenCampana, ServicioConsultasCampanas};
pub use use_cases::error::ErrorDeCampanas;
pub use use_cases::publico::{
    EtapaPublica, MedicionPublica, PaginaPublica, PaginasPublicas, ServicioPublico,
};
pub use use_cases::vista::{PasosVistos, pasos_de};

/// Lo del dominio que el adaptador HTTP necesita nombrar (no puede depender del dominio): las reglas, los estados y los pasos.
pub use campanas_domain::sitio::activo;
pub use campanas_domain::{
    Clave, CodigoPublico, Comprobaciones, ErrorCampanas as ErrorRegla, EstadoCampana, EstadoPaso, Etapa,
    Opcion, Pregunta, Registro, TipoPregunta,
};

pub use use_cases::pixel::{
    ActualizarPixel, GuardarComprobacionPixel, MedicionPixel, PaginaPixel, ResultadoPixel, ServicioPixel,
};

pub mod disenos;
pub use use_cases::sitio::{EntregaSitio, Sitios, SolicitudSitio, UsoSitio};
pub mod systeme;
