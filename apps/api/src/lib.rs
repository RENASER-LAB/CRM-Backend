//! Raíz de composición (`apps/api`): crea los adaptadores, los inyecta en los casos de uso y monta las rutas. Es el
//! único lugar que conoce a todos los módulos (sección 3 de `arquitectura.md`).

mod agente;
pub mod auditoria;
mod aviso_ia;
mod avisos;
pub mod campanas;
mod cobros;
pub mod documentos;
mod dominios;
pub mod eventos;
mod roles_base;
mod salidas;
mod studios;
mod trabajador_publicaciones;
mod trabajo_ofertas;
pub mod ventas;

pub use agente::{
    ConfigAgente, EntornoDelSistema, ErrorAgente, config_agente, procesar_un_pedido_ahora,
    trabajador_de_publicaciones,
};
use auditoria::{ServicioAuditoria, Unidas};
pub use aviso_ia::AvisoACoordinacion;
use avisos::ComandosUsuariosConAviso;
use axum::Router;
use axum::http::header;
use axum::middleware::from_fn_with_state;
use axum::routing::get;
use contactos_application::{ServicioComandosContactos, ServicioConsultasContactos};
use contactos_outbound::{EmpresasPorApi as EmpresasParaContactos, EscrituraContactosPg, LecturaContactosPg};
use conversaciones_application::{
    ServicioAdministracionChats, ServicioComandosChats, ServicioConsultasChats, ServicioMensajeria,
};
use conversaciones_outbound::{
    AsesoresPorApi, ContactosPorApi, EmpresasPorApi as EmpresasParaChats, EscrituraChatsPg, LecturaChatsPg,
    MarcasVisiblesPorApi as MarcasVisiblesParaChats, RelojDelSistema,
};
use empresas_application::{
    ServicioComandosEmpresas, ServicioComandosMarcas, ServicioConsultasEmpresas, ServicioConsultasMarcas,
};
use empresas_outbound::{EscrituraEmpresasPg, EscrituraMarcasPg, LecturaEmpresasPg, LecturaMarcasPg};
use ia_application::ServicioConsultasTrabajos;
use ia_outbound::LecturaIaPg;
use identidad_application::ServicioIdentidad;
use identidad_inbound::exigir_sesion;
use identidad_outbound::{
    ConfigKeycloak, ErrorConfig, IntrospeccionKeycloak, PersonasPorApi, RepoIdentidadesPg,
};
use notificaciones_application::{ConfigCola, ErrorConfigCola, ServicioCola, ServicioComandosNotificaciones};
use notificaciones_domain::PoliticaReintentos;
use notificaciones_inbound::ConfigTrabajador;
use notificaciones_outbound::{ConfigSmtp, CorreoSmtp, DatosSmtp, EnviosPg, ErrorConfigSmtp};
use plataforma::config::{Invitaciones, Keycloak, Smtp, Studios};
use plataforma::{bd, http};
use publicaciones_application::use_cases::{
    PedirPublicacion, ServicioConsultasPedidos, ServicioConsultasPublicaciones, ServicioImagenes,
};
use publicaciones_outbound::{
    AuditoriaPedidoPg, EmpresasActivas, ImagenesGuardadas, LecturaPublicacionesPg, MarcasDeEmpresas,
    MarcasVisiblesDeUsuarios, PedidosDeIa,
};
use roles_base::ComandosEmpresasConRolesBase;
pub use roles_base::{completar_roles_ahora, completar_roles_cada};
pub use salidas::{
    ComandosDeSalida, ConfigSalidas, ConsultasDeSalida, ErrorSalidas, PublicadorDelSistema, config_salidas,
    publicador, servicios_de_salida, trabajador_de_salidas,
};
use seguimiento_application::{ServicioComandosSeguimiento, ServicioConsultasSeguimiento};
use seguimiento_outbound::{
    AsesoresPorApi as AsesoresParaSeguimiento, ContactosPorApi as ContactosParaSeguimiento,
    EmpresasPorApi as EmpresasParaSeguimiento, EmpresasYMarcasPorApi as EmpresasYMarcasParaSeguimiento,
    EscrituraSeguimientoPg, LecturaSeguimientoPg, MarcasVisiblesPorApi as MarcasVisiblesParaSeguimiento,
    RelojDelSistema as RelojParaSeguimiento,
};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
pub use studios::{
    EntornoStudios, ErrorArranqueStudios, MontadorDePedidos, PasosDeProduccion, montador_de_pedidos,
    montador_de_produccion, pasos_de_produccion, servicios_de_studios, trabajador_de_studios,
};
use tokio::sync::watch;
use tokio::task::JoinHandle;
pub use trabajo_ofertas::trabajador_de_ofertas;
use usuarios_application::{
    ServicioComandosInvitaciones, ServicioComandosMarcasDePersona, ServicioComandosUsuarios,
    ServicioConsultasInvitaciones, ServicioConsultasUsuarios,
};
use usuarios_outbound::{
    ConfigCuentas, CuentasKeycloak, EmpresasPorApi, EscrituraInvitacionesPg, EscrituraUsuariosPg,
    InvitacionesPorCorreo, LecturaInvitacionesPg, LecturaUsuariosPg, MarcasPorApi, RelojDeInvitaciones,
    TokensAleatorios,
};

pub type ConsultasDeEmpresas = ServicioConsultasEmpresas<LecturaEmpresasPg>;
/// Los comandos de contactos con su adaptador de PostgreSQL y la consulta a empresas por su API. Implementan también
/// `contactos_api::BuscarOCrearContacto`, que usan chats y seguimiento.
pub type ComandosDeContactos =
    ServicioComandosContactos<EscrituraContactosPg, EmpresasParaContactos<ConsultasDeEmpresas>>;
/// Las consultas de contactos. Implementan también `contactos_api::ConsultaContactos`.
pub type ConsultasDeContactos =
    ServicioConsultasContactos<LecturaContactosPg, EmpresasParaContactos<ConsultasDeEmpresas>>;
pub type ConsultasDeUsuarios =
    ServicioConsultasUsuarios<LecturaUsuariosPg, EmpresasPorApi<ConsultasDeEmpresas>>;
/// Los comandos del equipo sobre los chats: su PostgreSQL, la consulta a empresas y a asesores por sus API y el reloj.
type ComandosDeChats = ServicioComandosChats<
    EscrituraChatsPg,
    EmpresasParaChats<ConsultasDeEmpresas>,
    AsesoresPorApi<ConsultasDeUsuarios>,
    RelojDelSistema,
    MarcasVisiblesParaChats<PersonasConMarcas>,
>;
/// El alta y la edición de números, plantillas y respuestas rápidas (`chats:administrar`).
type AdministracionDeChats = ServicioAdministracionChats<
    EscrituraChatsPg,
    EmpresasParaChats<ConsultasDeEmpresas>,
    AsesoresPorApi<ConsultasDeUsuarios>,
>;
type ConsultasDeChats = ServicioConsultasChats<
    LecturaChatsPg,
    EmpresasParaChats<ConsultasDeEmpresas>,
    AsesoresPorApi<ConsultasDeUsuarios>,
    MarcasVisiblesParaChats<PersonasConMarcas>,
>;
/// La mensajería de chats: el almacén de chats, la consulta a empresas y los contactos por su API. Implementa
/// `conversaciones_application::RecibirMensajes` (lo que escribe un contacto; sin ruta HTTP, lo usará la conexión con WhatsApp) y
/// `conversaciones_api::EncolarPlantilla`.
pub type MensajeriaDeChats = ServicioMensajeria<
    EscrituraChatsPg,
    EmpresasParaChats<ConsultasDeEmpresas>,
    ContactosPorApi<ComandosDeContactos>,
    RelojDelSistema,
>;
/// Los dos servicios de contactos juntos, como los ve seguimiento: busca o crea por teléfono con los comandos y lee los
/// resúmenes con las consultas, siempre por `contactos_api`.
pub type ContactosDeSeguimiento = ContactosParaSeguimiento<ComandosDeContactos, ConsultasDeContactos>;
/// Las consultas de marcas de empresas, por su API pública (`ConsultaMarcas`): seguimiento comprueba con ellas que la marca de un
/// registro desde una landing sea de la empresa.
pub type ConsultasDeMarcas = ServicioConsultasMarcas<LecturaMarcasPg, LecturaEmpresasPg>;
/// Los comandos de seguimiento con su adaptador de PostgreSQL, la consulta a empresas y a sus marcas por su API, el reloj del sistema y los
/// contactos por su API.
pub type ComandosDeSeguimiento = ServicioComandosSeguimiento<
    EscrituraSeguimientoPg,
    EmpresasYMarcasParaSeguimiento<ConsultasDeEmpresas, ConsultasDeMarcas>,
    RelojParaSeguimiento,
    ContactosDeSeguimiento,
    AsesoresParaSeguimiento<ConsultasDeUsuarios>,
    MarcasVisiblesParaSeguimiento<PersonasConMarcas>,
>;
/// Las consultas de seguimiento, con las mismas piezas que los comandos.
pub type ConsultasDeSeguimiento = ServicioConsultasSeguimiento<
    LecturaSeguimientoPg,
    EmpresasParaSeguimiento<ConsultasDeEmpresas>,
    RelojParaSeguimiento,
    ContactosDeSeguimiento,
    AsesoresParaSeguimiento<ConsultasDeUsuarios>,
    MarcasVisiblesParaSeguimiento<PersonasConMarcas>,
>;
type Identidad =
    ServicioIdentidad<IntrospeccionKeycloak, RepoIdentidadesPg, PersonasPorApi<ConsultasDeUsuarios>>;

/// El contrato OpenAPI de la API, escrito a mano en `docs/api/openapi.json` y embebido al compilar: lo que sirve
/// `GET /openapi.json` es siempre el archivo del repositorio.
const CONTRATO: &str = include_str!("../../../docs/api/openapi.json");

/// `GET /openapi.json`: responde [`CONTRATO`] como JSON, sin token (no es secreto). Lo monta [`aplicacion`] fuera de
/// `/v1` y de la sesión; Swagger UI y ZAP lo leen de aquí o del archivo.
fn rutas_contrato() -> Router {
    Router::new().route(
        "/openapi.json",
        get(|| async { ([(header::CONTENT_TYPE, "application/json")], CONTRATO) }),
    )
}

/// Corre las migraciones de cada módulo en orden de dependencia: usuarios y notificaciones apuntan a `empresas.empresas`,
/// identidad a `usuarios.usuarios`, integraciones a las membresías, publicaciones a los canales de conversaciones e ia a
/// publicaciones, conversaciones y usuarios (por eso migra casi al final). Solo
/// migra: los roles base de las empresas que no los tengan los completa [`completar_roles_cada`] por las API de los
/// módulos, sin que ninguno lea las tablas del otro.
pub async fn migrar(pool: &PgPool) -> Result<(), sqlx::Error> {
    bd::migrar(pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await?;
    bd::migrar(pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await?;
    bd::migrar(
        pool,
        identidad_outbound::migraciones(),
        identidad_outbound::ESQUEMA,
    )
    .await?;
    // Integraciones (spec 023) apunta a empresas y a las membresías de usuarios.
    bd::migrar(
        pool,
        integraciones_outbound::migraciones(),
        integraciones_outbound::ESQUEMA,
    )
    .await?;
    bd::migrar(
        pool,
        notificaciones_outbound::migraciones(),
        notificaciones_outbound::ESQUEMA,
    )
    .await?;
    bd::migrar(
        pool,
        contactos_outbound::migraciones(),
        contactos_outbound::ESQUEMA,
    )
    .await?;
    // Archivos apunta a empresas y usuarios (`subido_por`); publicaciones, a empresas, usuarios y archivos.
    bd::migrar(pool, archivos_outbound::migraciones(), archivos_outbound::ESQUEMA).await?;
    // Chats apunta a empresas, usuarios y contactos: va después de ellos.
    bd::migrar(
        pool,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await?;
    // Publicaciones apunta a empresas, usuarios, archivos y, desde la spec 023, a los canales de chats: va después de ellos.
    bd::migrar_hasta(
        pool,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
        publicaciones_outbound::ANTES_DE_CAMPANAS,
    )
    .await?;
    // Seguimiento apunta a empresas, usuarios y contactos.
    bd::migrar_hasta(
        pool,
        seguimiento_outbound::migraciones(),
        seguimiento_outbound::ESQUEMA,
        seguimiento_outbound::ANTES_DE_CAMPANAS,
    )
    .await?;
    // Ventas apunta a empresas (marcas), usuarios, contactos, archivos y seguimiento (oportunidades), y su 0004 pone la clave de
    // seguimiento.oportunidades a ventas.productos (excepción a ARCH-04, spec 020): por eso va DESPUÉS de seguimiento, nunca antes.
    bd::migrar(pool, ventas_outbound::migraciones(), ventas_outbound::ESQUEMA).await?;
    // Eventos apunta a empresas, contactos, seguimiento (leads), ventas (productos y pedidos) y conversaciones (plantillas y
    // mensajes): va antes de campañas.
    bd::migrar(pool, eventos_outbound::migraciones(), eventos_outbound::ESQUEMA).await?;
    // Spec 024: anuncios apunta a empresas (marcas), usuarios, archivos e integraciones; campañas, a ventas (productos), eventos (fechas) y
    // anuncios (cuentas y Pixels); webhooks, a empresas. Captación no tiene esquema.
    bd::migrar(pool, anuncios_outbound::migraciones(), anuncios_outbound::ESQUEMA).await?;
    bd::migrar(pool, campanas_outbound::migraciones(), campanas_outbound::ESQUEMA).await?;
    // IA apunta también a la campaña desde la 0007.
    bd::migrar(pool, ia_outbound::migraciones(), ia_outbound::ESQUEMA).await?;
    bd::migrar(
        pool,
        generador_outbound::migraciones(),
        generador_outbound::ESQUEMA,
    )
    .await?;
    // Ventas necesita seguimiento antes de crear las campañas. Ahora cada módulo completa sus propias claves.
    bd::migrar(
        pool,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
    )
    .await?;
    bd::migrar(
        pool,
        seguimiento_outbound::migraciones(),
        seguimiento_outbound::ESQUEMA,
    )
    .await?;
    bd::migrar(pool, webhooks_outbound::migraciones(), webhooks_outbound::ESQUEMA).await?;
    // Studios apunta a empresas (marcas); va al final y no lo usa ningún otro módulo.
    bd::migrar(pool, studios_outbound::migraciones(), studios_outbound::ESQUEMA).await
}

/// Arma los dos lados de contactos sobre el pool y la API de empresas: lo que [`aplicacion`] monta en sus rutas y lo que
/// otros módulos (chats, seguimiento) reciben por `contactos_api` (`BuscarOCrearContacto` y `ConsultaContactos`).
pub fn servicios_de_contactos(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
) -> (Arc<ComandosDeContactos>, Arc<ConsultasDeContactos>) {
    (
        Arc::new(ServicioComandosContactos::nuevo(
            EscrituraContactosPg::nuevo(pool.clone()),
            EmpresasParaContactos(Arc::clone(empresas)),
        )),
        Arc::new(ServicioConsultasContactos::nuevo(
            LecturaContactosPg::nuevo(pool.clone()),
            EmpresasParaContactos(Arc::clone(empresas)),
        )),
    )
}

/// El servicio de consultas de usuarios con las marcas de la empresa (`marcas_visibles` ignora las archivadas, spec 019). Sin
/// `con_marcas`, el servicio de usuarios no tiene marcas activas y quien tiene marcas asignadas no ve ninguna: los módulos que
/// filtran por marca lo piden con [`marcas_visibles_de_usuarios`].
pub type PersonasConMarcas = ServicioConsultasUsuarios<
    LecturaUsuariosPg,
    EmpresasPorApi<ConsultasDeEmpresas>,
    MarcasPorApi<ServicioConsultasMarcas<LecturaMarcasPg, LecturaEmpresasPg>>,
>;

/// Las marcas que ve cada persona, para que publicaciones (y chats, seguimiento…) filtren (spec 019): el servicio de consultas de
/// usuarios, por su API pública (`ConsultaPersonas::marcas_visibles`), sobre el mismo pool, con las marcas de la empresa por la
/// API pública de empresas.
pub fn marcas_visibles_de_usuarios(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
) -> MarcasVisiblesDeUsuarios<PersonasConMarcas> {
    MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas))
}

/// El servicio de consultas de usuarios que sí sabe qué marcas ve cada persona ([`PersonasConMarcas`]): lo comparten publicaciones y ventas
/// (por [`marcas_visibles_de_usuarios`]), chats y seguimiento (spec 028), cada uno con su adaptador a `usuarios_api::ConsultaPersonas`.
pub fn personas_con_marcas(pool: &PgPool, empresas: &Arc<ConsultasDeEmpresas>) -> PersonasConMarcas {
    let marcas = Arc::new(ServicioConsultasMarcas::nuevo(
        LecturaMarcasPg::nuevo(pool.clone()),
        LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    ServicioConsultasUsuarios::nuevo(
        LecturaUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(empresas)),
    )
    .con_marcas(MarcasPorApi(marcas))
}

/// Los tres servicios de chats: comandos, consultas y administración.
type ServiciosDeChats = (
    Arc<ComandosDeChats>,
    Arc<ConsultasDeChats>,
    Arc<AdministracionDeChats>,
);

/// El servicio de mensajería: los otros módulos lo usan para encolar plantillas (`conversaciones_api::EncolarPlantilla`,
/// recordatorios y confirmaciones) y recibe lo que escribe un contacto (`RecibirMensajes`). Va sobre el pool, la API de empresas y
/// la de contactos.
pub fn encolador_de_plantillas(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    contactos: &Arc<ComandosDeContactos>,
) -> Arc<MensajeriaDeChats> {
    Arc::new(ServicioMensajeria::nuevo(
        EscrituraChatsPg::nuevo(pool.clone()),
        EmpresasParaChats(Arc::clone(empresas)),
        ContactosPorApi(Arc::clone(contactos)),
        RelojDelSistema,
    ))
}

/// La consulta pública de canales (`conversaciones_api::ConsultaCanales`): la misma lectura de PostgreSQL de chats, que cada
/// pedido fija a la empresa. La usan los otros módulos (publicaciones) sin pasar por HTTP.
pub type ConsultaDeCanales = LecturaChatsPg;

/// Arma [`ConsultaDeCanales`] sobre el pool.
pub fn consulta_de_canales(pool: &PgPool) -> ConsultaDeCanales {
    LecturaChatsPg::nuevo(pool.clone())
}

/// Arma los tres servicios de chats sobre el pool y las API de los otros módulos: los comandos y las consultas del equipo (lo
/// que [`aplicacion`] monta en `/v1/empresas/{e}/…`) y el de administración (números, plantillas y respuestas rápidas, con
/// `chats:administrar`).
fn servicios_de_chats(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    usuarios: &Arc<ConsultasDeUsuarios>,
) -> ServiciosDeChats {
    // Las marcas que ve cada persona (spec 028): un solo servicio de usuarios con las marcas, para comandos y consultas.
    let personas = Arc::new(personas_con_marcas(pool, empresas));
    (
        Arc::new(ServicioComandosChats::nuevo(
            EscrituraChatsPg::nuevo(pool.clone()),
            EmpresasParaChats(Arc::clone(empresas)),
            AsesoresPorApi(Arc::clone(usuarios)),
            RelojDelSistema,
            MarcasVisiblesParaChats(Arc::clone(&personas)),
        )),
        Arc::new(ServicioConsultasChats::nuevo(
            LecturaChatsPg::nuevo(pool.clone()),
            EmpresasParaChats(Arc::clone(empresas)),
            AsesoresPorApi(Arc::clone(usuarios)),
            MarcasVisiblesParaChats(personas),
        )),
        Arc::new(ServicioAdministracionChats::nuevo(
            EscrituraChatsPg::nuevo(pool.clone()),
            EmpresasParaChats(Arc::clone(empresas)),
            AsesoresPorApi(Arc::clone(usuarios)),
        )),
    )
}

/// Arma los dos lados de seguimiento sobre el pool, la API de empresas y los servicios de contactos (por `contactos_api`):
/// lo que [`aplicacion`] monta en sus rutas.
pub fn servicios_de_seguimiento(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    comandos_contactos: &Arc<ComandosDeContactos>,
    consultas_contactos: &Arc<ConsultasDeContactos>,
    consultas_usuarios: &Arc<ConsultasDeUsuarios>,
) -> (Arc<ComandosDeSeguimiento>, Arc<ConsultasDeSeguimiento>) {
    let contactos =
        || ContactosParaSeguimiento(Arc::clone(comandos_contactos), Arc::clone(consultas_contactos));
    // Las marcas de la empresa (para comprobar la de un registro de landing) y las que ve cada persona (spec 028): un solo servicio de
    // usuarios con las marcas, para comandos y consultas.
    let marcas = Arc::new(ServicioConsultasMarcas::nuevo(
        LecturaMarcasPg::nuevo(pool.clone()),
        LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let personas = Arc::new(personas_con_marcas(pool, empresas));
    (
        Arc::new(ServicioComandosSeguimiento::nuevo(
            EscrituraSeguimientoPg::nuevo(pool.clone()),
            EmpresasYMarcasParaSeguimiento(Arc::clone(empresas), marcas),
            RelojParaSeguimiento,
            contactos(),
            AsesoresParaSeguimiento(Arc::clone(consultas_usuarios)),
            MarcasVisiblesParaSeguimiento(Arc::clone(&personas)),
        )),
        Arc::new(ServicioConsultasSeguimiento::nuevo(
            LecturaSeguimientoPg::nuevo(pool.clone()),
            EmpresasParaSeguimiento(Arc::clone(empresas)),
            RelojParaSeguimiento,
            contactos(),
            AsesoresParaSeguimiento(Arc::clone(consultas_usuarios)),
            MarcasVisiblesParaSeguimiento(personas),
        )),
    )
}

/// Cuánto se espera, desde que llega la señal de apagado, a que terminen los pedidos en curso y el envío de correo en curso,
/// todo a la vez. Un envío puede tardar hasta 30 s (el tiempo máximo de `ConfigSmtp`) más lo que tarda en registrar su
/// resultado; los pedidos tienen 10 s por defecto. La vuelta de roles base no se espera: se cancela al apagar (su tope de
/// 30 s solo acota cuánto podría tardar si la cancelación llegara tarde). 45 s deja 15 s de margen sobre el envío. Pasado el tope se cierra igual: un correo a medias vence
/// su arriendo y se reintenta, y los roles se completan en la vuelta siguiente.
pub const TOPE_APAGADO: Duration = Duration::from_secs(45);

/// Cuántos correos toma el trabajador por vuelta. Se mandan uno tras otro, así que el lote entero tiene que caber en el
/// arriendo: [`ConfigCola::nueva`] lo exige y `config_correo` falla (y el servicio no arranca) si no cabe.
const LOTE_DE_CORREOS: u16 = 5;
/// Cuánto se reserva un lote tomado: 5 envíos de hasta 30 s (el tiempo máximo de `ConfigSmtp`) son 150 s, más 30 s de
/// margen, y sobra para que un trabajador lento no pierda sus envíos antes de tiempo.
const ARRIENDO_DE_CORREOS: Duration = Duration::from_secs(300);
/// Intentos por correo y espera entre ellos: 30 s, 1 min, 2 min… hasta 1 h; al octavo intento pasa a `fallido`.
const INTENTOS_DE_CORREO: u32 = 8;
const ESPERA_BASE_DE_CORREO: Duration = Duration::from_secs(30);
const ESPERA_MAXIMA_DE_CORREO: Duration = Duration::from_secs(3600);

/// Arma la aplicación. En cada módulo hay un servicio de comandos y otro de consultas, con su adaptador de PostgreSQL
/// cada uno sobre el mismo pool. Usuarios consulta a empresas por su API (`ConsultaEmpresas`) e identidad consulta a
/// usuarios por la suya (`ConsultaPersonas`). Crear una empresa pide además sus roles base a usuarios por
/// `AsegurarRolesBase` ([`ComandosEmpresasConRolesBase`]) y agregar a una persona encola su aviso por correo con
/// `EncolarAviso` ([`ComandosUsuariosConAviso`]); el trabajador que manda esos correos es [`trabajador_de_correo`].
/// La auditoría de una empresa junta la de todos los módulos que la guardan, cada uno por su API
/// ([`auditoria::Unidas`]). Las rutas de empresas, sus marcas y usuarios exigen sesión con [`exigir_sesion`]; `salud`,
/// `listo` y `openapi.json` ([`rutas_contrato`]), no. Todo va envuelto en las capas de resiliencia de
/// [`http::con_capas`]. Falla si la configuración de Keycloak no sirve.
pub fn aplicacion(pool: PgPool, tiempo_pedido: Duration, keycloak: Keycloak) -> Result<Router, ErrorConfig> {
    aplicacion_con_archivos(pool, tiempo_pedido, keycloak, None)
}

/// Lo mismo que [`aplicacion`] con la carpeta donde se guardan los archivos (`CRM_DIR_ARCHIVOS`): ventas la usa para las capturas
/// de pago. Sin carpeta (`None`), las rutas de captura responden 503 y todo lo demás funciona igual. Llama a [`aplicacion_entera`].
pub fn aplicacion_con_archivos(
    pool: PgPool,
    tiempo_pedido: Duration,
    keycloak: Keycloak,
    dir_archivos: Option<std::path::PathBuf>,
) -> Result<Router, ErrorConfig> {
    aplicacion_entera(
        pool,
        tiempo_pedido,
        keycloak,
        dir_archivos,
        Invitaciones::default(),
    )
}

/// Igual que [`aplicacion`], con la configuración de las invitaciones (spec 013, pieza B). Llama a [`aplicacion_entera`] sin
/// carpeta de archivos; la usan las pruebas que invitan.
pub fn aplicacion_con_invitaciones(
    pool: PgPool,
    tiempo_pedido: Duration,
    keycloak: Keycloak,
    invitaciones: Invitaciones,
) -> Result<Router, ErrorConfig> {
    aplicacion_entera(pool, tiempo_pedido, keycloak, None, invitaciones)
}

/// La aplicación con todo lo que `main` configura: la carpeta de archivos de ventas (capturas de pago; `None` = las rutas de
/// captura responden 503) y las invitaciones (spec 013, pieza B): la cuenta de servicio de Keycloak (`CuentasKeycloak`, solo si
/// hay cliente y secreto; el emisor es el mismo `KEYCLOAK_EMISOR`) y la dirección del frontend para el enlace del correo. Las
/// invitaciones usan a notificaciones por `EncolarAviso` ([`InvitacionesPorCorreo`]) y a empresas por su API. Falla si la
/// configuración no sirve.
pub fn aplicacion_entera(
    pool: PgPool,
    tiempo_pedido: Duration,
    keycloak: Keycloak,
    dir_archivos: Option<std::path::PathBuf>,
    invitaciones: Invitaciones,
) -> Result<Router, ErrorConfig> {
    let captacion = plataforma::config::Captacion::default();
    aplicacion_completa(
        pool,
        tiempo_pedido,
        keycloak,
        dir_archivos,
        invitaciones,
        &captacion,
        None,
    )
    .map(|(r, _)| r)
}

/// Como [`aplicacion_entera`], con la configuración del receptor de registro de las landings (spec 024) y, si se da el aviso
/// de apagado, el trabajador de la cola de salida ([`campanas::trabajador_de_salida`]) para esperarlo al apagar.
pub fn aplicacion_completa(
    pool: PgPool,
    tiempo_pedido: Duration,
    keycloak: Keycloak,
    dir_archivos: Option<std::path::PathBuf>,
    invitaciones: Invitaciones,
    captacion: &plataforma::config::Captacion,
    apagado: Option<tokio::sync::watch::Receiver<bool>>,
) -> Result<(Router, Option<tokio::task::JoinHandle<()>>), ErrorConfig> {
    aplicacion_http(
        pool,
        tiempo_pedido,
        keycloak,
        dir_archivos,
        invitaciones,
        (captacion, &[]),
        apagado,
    )
}

/// El dominio de ensayo se resuelve antes del CORS de la API. Comparte receptor, límites y pool.
pub fn aplicacion_http(
    pool: PgPool,
    tiempo_pedido: Duration,
    keycloak: Keycloak,
    dir_archivos: Option<std::path::PathBuf>,
    invitaciones: Invitaciones,
    (captacion, origenes): (&plataforma::config::Captacion, &[axum::http::HeaderValue]),
    apagado: Option<tokio::sync::watch::Receiver<bool>>,
) -> Result<(Router, Option<tokio::task::JoinHandle<()>>), ErrorConfig> {
    aplicacion_con_studios(
        pool,
        tiempo_pedido,
        keycloak,
        dir_archivos,
        invitaciones,
        (captacion, origenes),
        apagado,
        Studios::default(),
    )
}

/// Lo mismo que [`aplicacion_http`] con la configuración de Studios (spec 041): las carpetas, los tiempos y el montaje. La usa `main`;
/// [`aplicacion_http`] pasa la de por defecto (apagado, carpetas locales) para que las pruebas de los demás módulos no cambien.
#[allow(clippy::too_many_arguments)]
pub fn aplicacion_con_studios(
    pool: PgPool,
    tiempo_pedido: Duration,
    keycloak: Keycloak,
    dir_archivos: Option<std::path::PathBuf>,
    invitaciones: Invitaciones,
    (captacion, origenes): (&plataforma::config::Captacion, &[axum::http::HeaderValue]),
    apagado: Option<tokio::sync::watch::Receiver<bool>>,
    studios: Studios,
) -> Result<(Router, Option<tokio::task::JoinHandle<()>>), ErrorConfig> {
    let consultas_empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    let comandos_usuarios = Arc::new(ServicioComandosUsuarios::nuevo(
        EscrituraUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&consultas_empresas)),
    ));
    let consultas_usuarios = Arc::new(consultas_de_usuarios(&pool, &consultas_empresas));
    let avisos = Arc::new(ServicioComandosNotificaciones::nuevo(EnviosPg::nuevo(
        pool.clone(),
    )));
    let comandos_usuarios_con_aviso = Arc::new(ComandosUsuariosConAviso::nuevo(
        Arc::clone(&comandos_usuarios),
        Arc::clone(&consultas_empresas),
        Arc::clone(&avisos),
    ));
    // Invitaciones (spec 013, pieza B): comandos y consultas propios sobre el mismo pool; la cuenta de Keycloak y el correo son
    // adaptadores de salida que hablan con identidad por HTTP y con notificaciones por su API pública.
    let cuentas = match (invitaciones.cliente, invitaciones.secreto) {
        (Some(cliente), Some(secreto)) => CuentasKeycloak::nuevo(ConfigCuentas {
            emisor: keycloak.emisor.clone(),
            cliente,
            secreto,
        })
        .map_err(|e| ErrorConfig::Http(e.to_string()))?,
        _ => CuentasKeycloak::sin_configurar(),
    };
    let comandos_invitaciones = Arc::new(ServicioComandosInvitaciones::nuevo(
        EscrituraInvitacionesPg::nuevo(pool.clone()),
        EscrituraInvitacionesPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&consultas_empresas)),
        RelojDeInvitaciones,
        TokensAleatorios,
        cuentas,
        InvitacionesPorCorreo::nuevo(avisos, Arc::clone(&consultas_empresas), &invitaciones.url_app),
    ));
    let consultas_invitaciones = Arc::new(ServicioConsultasInvitaciones::nuevo(
        LecturaInvitacionesPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&consultas_empresas)),
    ));
    let comandos_empresas = Arc::new(ComandosEmpresasConRolesBase::nuevo(
        Arc::new(ServicioComandosEmpresas::nuevo(EscrituraEmpresasPg::nuevo(
            pool.clone(),
        ))),
        Arc::clone(&comandos_usuarios),
    ));
    let consultas_auditoria = Arc::new(ServicioAuditoria::nuevo(
        Arc::clone(&consultas_empresas),
        Unidas(
            Unidas(
                Unidas(
                    Unidas(
                        Unidas(
                            Unidas(
                                LecturaEmpresasPg::nuevo(pool.clone()),
                                LecturaUsuariosPg::nuevo(pool.clone()),
                            ),
                            LecturaContactosPg::nuevo(pool.clone()),
                        ),
                        LecturaChatsPg::nuevo(pool.clone()),
                    ),
                    LecturaSeguimientoPg::nuevo(pool.clone()),
                ),
                // Ventas y eventos (spec 020): sus auditorías entran igual que las demás, por su propio esquema.
                ventas_outbound::LecturaVentasPg::nuevo(pool.clone()),
            ),
            Unidas(
                eventos_outbound::LecturaEventosPg::nuevo(pool.clone()),
                // Anuncios y campañas (spec 024).
                Unidas(
                    Unidas(
                        anuncios_outbound::LecturaAnunciosPg::nuevo(pool.clone()),
                        campanas_outbound::LecturaCampanasPg::nuevo(pool.clone()),
                    ),
                    // Generador, publicaciones, IA y Studios (issue #132). Que no falte ninguno lo prueba auditoria_completa.rs.
                    Unidas(
                        Unidas(
                            generador_outbound::LecturaAuditoriaGeneradorPg::nuevo(pool.clone()),
                            publicaciones_outbound::LecturaPublicacionesPg::nuevo(pool.clone()),
                        ),
                        Unidas(
                            LecturaIaPg::nuevo(pool.clone()),
                            studios_outbound::LecturaStudiosPg::nuevo(pool.clone()),
                        ),
                    ),
                ),
            ),
        ),
    ));
    let (comandos_contactos, consultas_contactos) = servicios_de_contactos(&pool, &consultas_empresas);
    let (comandos_chats, consultas_chats, administracion_chats) =
        servicios_de_chats(&pool, &consultas_empresas, &consultas_usuarios);
    let (comandos_seguimiento, consultas_seguimiento) = servicios_de_seguimiento(
        &pool,
        &consultas_empresas,
        &comandos_contactos,
        &consultas_contactos,
        &consultas_usuarios,
    );
    let eventos = eventos::servicios_de_eventos(&pool, &consultas_empresas, &consultas_contactos);
    // Campañas, landings y el receptor de registro (spec 024, B1): entregan a seguimiento y encolan la confirmación en chats.
    let mensajeria = encolador_de_plantillas(&pool, &consultas_empresas, &comandos_contactos);
    let campanas = campanas::servicios_de_campanas(
        &pool,
        &consultas_empresas,
        (&comandos_seguimiento, &consultas_seguimiento),
        &mensajeria,
        &eventos.inscripciones,
        dir_archivos.as_ref(),
        (captacion, apagado.as_ref()),
    )?;
    let salida = apagado.and_then(|a| {
        let generador = campanas
            .generador
            .map(|s| campanas::trabajador_del_generador(s, a.clone()));
        let salida = campanas::trabajador_de_salida(
            &pool,
            std::sync::Arc::clone(&campanas.receptor),
            captacion.intervalo_salida,
            a,
        );
        let mut tareas = campanas.trabajos_meta;
        tareas.extend(salida);
        tareas.extend(generador);
        (!tareas.is_empty()).then(|| {
            tokio::spawn(async move {
                for tarea in tareas {
                    if tarea.await.is_err() {
                        tracing::error!("un trabajador de campañas terminó de forma inesperada");
                    }
                }
            })
        })
    });
    // Ventas (spec 020): productos, pedidos, enlaces, pagos con captura y reembolsos.
    let (comandos_ventas, consultas_ventas) =
        ventas::servicios_de_ventas(&pool, &consultas_empresas, dir_archivos.clone());
    // Marcas de la empresa (spec 012, T1): comandos y consultas propios; leen el estado de la empresa por los puertos del
    // mismo módulo, no por su API pública.
    let comandos_marcas = Arc::new(ServicioComandosMarcas::nuevo(
        EscrituraMarcasPg::nuevo(pool.clone()),
        EscrituraEmpresasPg::nuevo(pool.clone()),
    ));
    let consultas_marcas = Arc::new(ServicioConsultasMarcas::nuevo(
        LecturaMarcasPg::nuevo(pool.clone()),
        LecturaEmpresasPg::nuevo(pool.clone()),
    ));
    let dir_archivos_imagenes = dir_archivos.clone();
    // La página de pago (spec 029): el enlace lo crea el equipo; verla y subir la captura van fuera de la sesión.
    let pago = ventas::pagina_de_ventas(
        &pool,
        &consultas_empresas,
        &consultas_marcas,
        dir_archivos,
        &invitaciones.url_app,
    );
    // Marcas por persona (spec 019): asignarlas es un servicio aparte de los comandos de usuarios porque consulta las marcas de
    // la empresa por la API pública de empresas; la lectura (`GET`) es la de las consultas de usuarios.
    let comandos_marcas_de_persona = Arc::new(ServicioComandosMarcasDePersona::nuevo(
        EscrituraUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&consultas_empresas)),
        MarcasPorApi(Arc::clone(&consultas_marcas)),
    ));
    let identidad: Arc<Identidad> = Arc::new(ServicioIdentidad::nuevo(
        IntrospeccionKeycloak::nuevo(ConfigKeycloak {
            emisor: keycloak.emisor,
            url_introspeccion: keycloak.url_introspeccion,
            cliente: keycloak.cliente,
            secreto: keycloak.secreto,
        })?,
        RepoIdentidadesPg::nuevo(pool.clone()),
        PersonasPorApi(Arc::clone(&consultas_usuarios)),
    ));
    // Publicaciones (spec 012, T9): pedir deja el pedido en la cola de IA (`ia_trabajos`) y ver/listar leen por SQL directo; el
    // trabajador que lo produce es [`trabajador_de_publicaciones`]. Cada servicio arma sus propios adaptadores sobre el mismo
    // pool; hablan con empresas por su API pública.
    let pedir_publicaciones = Arc::new(PedirPublicacion::nuevo(
        EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
            pool.clone(),
        ))),
        MarcasDeEmpresas(ServicioConsultasMarcas::nuevo(
            LecturaMarcasPg::nuevo(pool.clone()),
            LecturaEmpresasPg::nuevo(pool.clone()),
        )),
        agente::cola_de_pedidos(&pool, agente::config_para_encolar().map_err(a_error_de_config)?),
        AuditoriaPedidoPg::nuevo(pool.clone()),
        EntornoDelSistema,
        marcas_visibles_de_usuarios(&pool, &consultas_empresas),
    ));
    let consultas_publicaciones = Arc::new(ServicioConsultasPublicaciones::nuevo(
        LecturaPublicacionesPg::nuevo(pool.clone()),
        EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
            pool.clone(),
        ))),
        marcas_visibles_de_usuarios(&pool, &consultas_empresas),
    ));
    // La imagen de una lámina sale de la misma carpeta donde el agente la guardó; sin carpeta, 503.
    let imagenes_de_publicaciones = Arc::new(ServicioImagenes::nuevo(
        LecturaPublicacionesPg::nuevo(pool.clone()),
        EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
            pool.clone(),
        ))),
        marcas_visibles_de_usuarios(&pool, &consultas_empresas),
        ImagenesGuardadas(dir_archivos_imagenes.map(|dir| {
            archivos_application::ServicioConsultasArchivos::nuevo(
                archivos_outbound::LecturaArchivosPg::nuevo(pool.clone()),
                archivos_outbound::AlmacenEnDisco::nuevo(dir),
            )
        })),
    ));
    // Cómo va un pedido: el trabajo de la cola de IA que lo produce, visto por la consulta pública de IA.
    let consultas_pedidos = Arc::new(ServicioConsultasPedidos::nuevo(
        PedidosDeIa::nuevo(ServicioConsultasTrabajos::nuevo(LecturaIaPg::nuevo(pool.clone()))),
        EmpresasActivas(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
            pool.clone(),
        ))),
        marcas_visibles_de_usuarios(&pool, &consultas_empresas),
    ));
    // Aprobar y publicar (spec 023): comandos y consultas de salida; el trabajador que publica es [`trabajador_de_salidas`].
    let (comandos_salida, consultas_salida) = servicios_de_salida(&pool, &consultas_empresas);
    // Documentos de la IA (spec 025): rutas propias; consultan empresas, marcas y roles por las API de esos módulos.
    let rutas_documentos = documentos::rutas(&pool, &consultas_empresas, &consultas_marcas);
    // Studios (spec 041): producciones de video por marca. Pedir y ver van por la base; el trabajador es [`trabajador_de_studios`].
    let (comandos_studios, consultas_studios) =
        servicios_de_studios(&pool, &consultas_empresas, &studios, tiempo_pedido);
    let protegidas = Router::new()
        .merge(empresas_inbound::rutas(comandos_empresas, consultas_empresas))
        .merge(empresas_inbound::rutas_marcas(comandos_marcas, consultas_marcas))
        .merge(usuarios_inbound::rutas(
            comandos_usuarios_con_aviso,
            Arc::clone(&consultas_usuarios),
        ))
        .merge(usuarios_inbound::rutas_de_marcas(
            comandos_marcas_de_persona,
            consultas_usuarios,
        ))
        .merge(usuarios_inbound::rutas_invitaciones(
            comandos_invitaciones,
            consultas_invitaciones,
        ))
        .merge(contactos_inbound::rutas(comandos_contactos, consultas_contactos))
        .merge(conversaciones_inbound::rutas(
            comandos_chats,
            consultas_chats,
            administracion_chats,
        ))
        .merge(seguimiento_inbound::rutas(
            comandos_seguimiento,
            consultas_seguimiento,
        ))
        .merge(ventas_inbound::rutas(
            comandos_ventas,
            consultas_ventas,
            pago.enlaces,
        ))
        .merge(ventas_inbound::rutas_de_cobros(pago.ajustes))
        .merge(eventos_inbound::rutas(eventos_inbound::Servicios {
            eventos: eventos.eventos,
            inscripciones: eventos.inscripciones,
            puerta: eventos.puerta,
            espera: eventos.espera,
            consultas: eventos.consultas,
        }))
        .merge(auditoria::rutas(consultas_auditoria))
        .merge(identidad_inbound::rutas())
        .merge(publicaciones_inbound::rutas(
            pedir_publicaciones,
            consultas_publicaciones,
            consultas_pedidos,
            imagenes_de_publicaciones,
        ))
        .merge(campanas.protegidas)
        .merge(publicaciones_inbound::rutas_de_salida(
            comandos_salida,
            consultas_salida,
        ))
        .merge(rutas_documentos)
        .merge(studios_inbound::rutas(comandos_studios, consultas_studios))
        .route_layer(from_fn_with_state(identidad, exigir_sesion::<Identidad>));
    // Las públicas de la 024 (`/l/…`) van fuera de la sesión: se protegen por código, firma, tope y 404 uniforme.
    let rutas = protegidas
        .merge(http::rutas_salud(pool))
        .merge(rutas_contrato())
        .merge(ventas_inbound::rutas_publicas(pago.pagina, pago.capturas))
        .merge(campanas.publicas.clone());
    let api = http::con_cors(http::con_capas(rutas, tiempo_pedido), origenes);
    let app = match &captacion.dominios {
        Some(config) => dominios::separar(
            api,
            config.clone(),
            campanas.publico,
            campanas.publicas,
            tiempo_pedido,
        ),
        None => api,
    };
    Ok((app, salida))
}

/// Las consultas de usuarios sobre `pool`, que preguntan a empresas por su API. Las usan las rutas de usuarios y, por la API
/// pública `RolesDeEmpresa`, los documentos de la IA (spec 025).
pub fn consultas_de_usuarios(pool: &PgPool, empresas: &Arc<ConsultasDeEmpresas>) -> ConsultasDeUsuarios {
    ServicioConsultasUsuarios::nuevo(
        LecturaUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(empresas)),
    )
}

/// La configuración mínima de la cola de pedidos de publicaciones no sirvió: no debería pasar (son valores fijos y válidos),
/// pero `aplicacion` devuelve el error de configuración que ya tenía.
fn a_error_de_config(e: ErrorAgente) -> ErrorConfig {
    ErrorConfig::Http(e.to_string())
}

/// Por qué la configuración del correo no sirve.
#[derive(Debug, thiserror::Error)]
pub enum ErrorCorreo {
    #[error(transparent)]
    Smtp(#[from] ErrorConfigSmtp),
    #[error(transparent)]
    Cola(#[from] ErrorConfigCola),
}

/// La configuración del correo ya validada: el servidor SMTP y la cola que lo alimenta.
pub struct ConfigCorreo {
    smtp: ConfigSmtp,
    cola: ConfigCola,
}

impl ConfigCorreo {
    /// El modo de conexión, para las trazas de arranque.
    pub fn modo(&self) -> notificaciones_outbound::ModoSmtp {
        self.smtp.modo()
    }
}

/// Valida la configuración del correo: las reglas de [`ConfigSmtp::validar`] (modo, host de loopback en el modo local,
/// credenciales) y que el arriendo de la cola cubra un lote entero de envíos de hasta [`ConfigSmtp::tiempo_por_envio`]
/// ([`ConfigCola::nueva`]). `main` la llama antes de migrar: si no sirve, el servicio no arranca y no se manda nada.
pub fn config_correo(smtp: &Smtp) -> Result<ConfigCorreo, ErrorCorreo> {
    let smtp = ConfigSmtp::validar(DatosSmtp {
        modo: &smtp.modo,
        host: &smtp.host,
        puerto: smtp.puerto,
        usuario: smtp.usuario.as_deref(),
        clave: smtp.clave.as_deref(),
        remitente: &smtp.remitente,
    })?;
    let cola = ConfigCola::nueva(
        LOTE_DE_CORREOS,
        ARRIENDO_DE_CORREOS,
        smtp.tiempo_por_envio(),
        PoliticaReintentos::nueva(INTENTOS_DE_CORREO, ESPERA_BASE_DE_CORREO, ESPERA_MAXIMA_DE_CORREO),
    )?;
    Ok(ConfigCorreo { smtp, cola })
}

/// Lanza el trabajador que manda los correos de la cola: [`ServicioCola`] sobre [`EnviosPg`] (la cola en PostgreSQL) y
/// [`CorreoSmtp`] (`lettre`), movido por el trabajador supervisado de `notificaciones-inbound`. Corre hasta que `apagado`
/// valga `true`; el `JoinHandle` se espera al apagar para no cortar un envío a la mitad. Falla si no se puede preparar la
/// conexión TLS.
pub fn trabajador_de_correo(
    pool: PgPool,
    config: &ConfigCorreo,
    apagado: watch::Receiver<bool>,
) -> Result<JoinHandle<()>, ErrorConfigSmtp> {
    let servicio = ServicioCola::nuevo(
        EnviosPg::nuevo(pool),
        CorreoSmtp::nuevo(&config.smtp)?,
        config.cola,
    );
    Ok(notificaciones_inbound::lanzar(
        Arc::new(servicio),
        ConfigTrabajador::default(),
        apagado,
    ))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn smtp_local() -> Smtp {
        Smtp {
            modo: "local".into(),
            host: "127.0.0.1".into(),
            puerto: None,
            usuario: None,
            clave: None,
            remitente: "CRM Renaser <crm@renaser.pe>".into(),
        }
    }

    #[test]
    fn el_lote_de_produccion_cabe_en_su_arriendo_en_cada_modo() {
        let tls = Smtp {
            modo: "starttls".into(),
            host: "smtp.renaser.pe".into(),
            usuario: Some("crm".into()),
            clave: Some("clave".into()),
            ..smtp_local()
        };
        assert!(config_correo(&smtp_local()).is_ok());
        assert!(config_correo(&tls).is_ok());
    }

    #[test]
    fn el_tope_de_apagado_deja_terminar_la_vuelta_de_roles_en_curso() {
        assert!(
            TOPE_APAGADO >= roles_base::TOPE_DE_UNA_VUELTA + Duration::from_secs(10),
            "{TOPE_APAGADO:?} no alcanza para una vuelta de roles"
        );
    }

    // Aceptación: 010-R7, 010-R16
    #[test]
    fn el_tope_de_apagado_deja_terminar_el_envio_en_curso() {
        let tiempo = config_correo(&smtp_local()).unwrap().smtp.tiempo_por_envio();
        assert!(
            TOPE_APAGADO >= tiempo + Duration::from_secs(10),
            "{TOPE_APAGADO:?} no alcanza para {tiempo:?}"
        );
    }

    #[test]
    fn las_constantes_de_produccion_respetan_la_relacion_lote_por_tiempo_mas_margen() {
        // Si alguien sube el lote o baja el arriendo sin pensar, esta prueba (y el arranque) fallan: otro trabajador podría
        // retomar un envío vencido y el correo saldría dos veces.
        let tiempo = config_correo(&smtp_local()).unwrap().smtp.tiempo_por_envio();
        let necesario = tiempo * u32::from(LOTE_DE_CORREOS) + notificaciones_application::MARGEN_DEL_ARRIENDO;
        assert!(
            ARRIENDO_DE_CORREOS >= necesario,
            "arriendo {ARRIENDO_DE_CORREOS:?} < {necesario:?}"
        );
        assert!(matches!(
            ConfigCola::nueva(
                LOTE_DE_CORREOS * 2,
                necesario,
                tiempo,
                PoliticaReintentos::nueva(1, Duration::ZERO, Duration::ZERO)
            ),
            Err(ErrorConfigCola::ArriendoCorto { .. })
        ));
    }
}
