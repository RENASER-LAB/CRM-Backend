//! La composición de la spec 024 (B1): anuncios (cuentas y biblioteca de la marca), campañas (con su landing, pasos y la página
//! pública), el receptor único de registro (`captacion`) y la cola de salida de webhooks con su trabajador. Cada módulo habla con
//! los otros por su API pública; aquí solo se conectan. Las rutas con sesión van en [`Campanas::protegidas`] y las públicas
//! (`/l/…`), fuera de `exigir_sesion`, en [`Campanas::publicas`].

mod meta;

use crate::trabajador_publicaciones::{ConfigTrabajador, Resultado, lanzar};
use crate::{
    ComandosDeSeguimiento, ConsultasDeEmpresas, MensajeriaDeChats, PersonasConMarcas, personas_con_marcas,
};
use anuncios_application::{ServicioComandosAnuncios, ServicioConsultasAnuncios};
use anuncios_outbound::{EscrituraAnunciosPg, LecturaAnunciosPg};
use archivos_application::{ServicioComandosArchivos, ServicioConsultasArchivos};
use archivos_outbound::{AlmacenEnDisco, EscrituraArchivosPg, LecturaArchivosPg};
use axum::Router;
use axum::http::HeaderName;
use campanas_application::{
    ArchivosDePagina, ErrorArchivo, PuertosComandos, ServicioComandosCampanas, ServicioConsultasCampanas,
    ServicioPublico,
};
use campanas_outbound::{
    AnunciosPorApi, ArchivosPorApi, EntornoDelSistema, EscrituraCampanasPg, LecturaCampanasPg,
    ProductosPorApi,
};
use captacion_application::{ConfigTope, ServicioRegistro, TopeDeRegistros};
use captacion_outbound::{
    CampanasPorApi, ConfirmacionesPorApi, InscripcionesPorApi, RecuperarRegistros, SalidaPorApi,
    SeguimientoPorApi,
};
use kernel::{EmpresaId, ErrorAlmacen, UsuarioId};
use plataforma::config::Captacion;
use sqlx::PgPool;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use uuid::Uuid;
use ventas_application::ServicioConsultasVentas;
use ventas_outbound::LecturaVentasPg;
use webhooks_application::{ConfigSalida, TrabajadorDeSalida};
use webhooks_outbound::ColaDeSalidaPg;

/// Las consultas de anuncios, también su API pública (`ConsultaAnuncios`).
type ConsultasDeAnuncios = ServicioConsultasAnuncios<
    LecturaAnunciosPg,
    anuncios_outbound::EmpresasPorApi<ConsultasDeEmpresas>,
    anuncios_outbound::MarcasVisiblesDeUsuarios<PersonasConMarcas>,
>;
type ComandosDeAnuncios = ServicioComandosAnuncios<
    EscrituraAnunciosPg,
    LecturaAnunciosPg,
    anuncios_outbound::EmpresasPorApi<ConsultasDeEmpresas>,
    anuncios_outbound::MarcasVisiblesDeUsuarios<PersonasConMarcas>,
>;
type Productos =
    ProductosPorApi<ServicioConsultasVentas<LecturaVentasPg>, eventos_outbound::LecturaEventosPg>;
type Anuncios = AnunciosPorApi<ConsultasDeAnuncios>;
type GuardarArchivos = ServicioComandosArchivos<EscrituraArchivosPg, EscrituraArchivosPg, AlmacenEnDisco>;
type LeerArchivos = ServicioConsultasArchivos<LecturaArchivosPg, AlmacenEnDisco>;
pub(crate) type Publico = ServicioPublico<
    EscrituraCampanasPg,
    LecturaCampanasPg,
    Productos,
    PaginasEnArchivos,
    EntornoDelSistema,
    campanas_outbound::EmpresasPorApi<ConsultasDeEmpresas>,
    Anuncios,
>;
type Receptor = ServicioRegistro<
    CampanasPorApi<Publico>,
    SeguimientoPorApi<ComandosDeSeguimiento>,
    InscripcionesPorApi<crate::eventos::ComandosDeInscripcionesArmados>,
    ConfirmacionesPorApi<MensajeriaDeChats>,
    SalidaPorApi<ColaDeSalidaPg>,
>;

/// El paquete del generador admite 30 MB. El comando de subida manual conserva su tope de 5 MB.
fn tope_de_pagina() -> NonZeroU64 {
    NonZeroU64::MIN.saturating_add(30 * 1024 * 1024 - 1)
}

/// Las páginas en `archivos`: con carpeta, el servicio de archivos; sin ella, guardar y leer responden «no disponible».
pub struct PaginasEnArchivos(Option<ArchivosPorApi<GuardarArchivos, LeerArchivos>>);

impl ArchivosDePagina for PaginasEnArchivos {
    /// Valida antes de delegar el guardado al servicio común de archivos.
    async fn validar_subida(&self, bytes: Vec<u8>, tipo: &'static str) -> Result<Vec<u8>, ErrorArchivo> {
        campanas_outbound::validar_subida(bytes, tipo).await
    }

    async fn guardar_pagina(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo: &'static str,
        subido_por: Option<UsuarioId>,
    ) -> Result<Uuid, ErrorArchivo> {
        match &self.0 {
            Some(a) => a.guardar_pagina(empresa, bytes, tipo, subido_por).await,
            None => Err(ErrorArchivo::Almacen(ErrorAlmacen::NoDisponible)),
        }
    }

    /// Una lectura no disponible deja el registro anterior para revisión manual.
    async fn regla_de_paquete(
        &self,
        empresa: EmpresaId,
        archivo: Uuid,
        codigo: String,
        preguntas: &[campanas_application::Pregunta],
        respondidas: Vec<Uuid>,
    ) -> Option<(bool, Option<i16>)> {
        self.0
            .as_ref()?
            .regla_de_paquete(empresa, archivo, codigo, preguntas, respondidas)
            .await
    }

    /// La lista de páginas permitidas se aplica incluso cuando se ha firmado el enlace.
    fn recurso(&self, bytes: Vec<u8>, tipo: String, ruta: &str) -> Option<(Vec<u8>, String)> {
        campanas_outbound::recurso_web(bytes, tipo, ruta)
    }

    async fn leer(
        &self,
        empresa: EmpresaId,
        archivo: Uuid,
    ) -> Result<Option<(Vec<u8>, String)>, ErrorAlmacen> {
        match &self.0 {
            Some(a) => a.leer(empresa, archivo).await,
            None => Err(ErrorAlmacen::NoDisponible),
        }
    }
}

/// Arma las páginas sobre la carpeta de archivos.
fn paginas(pool: &PgPool, dir: Option<&PathBuf>) -> PaginasEnArchivos {
    PaginasEnArchivos(dir.map(|dir| ArchivosPorApi {
        guardar: Arc::new(ServicioComandosArchivos::nuevo(
            EscrituraArchivosPg::nuevo(pool.clone()),
            EscrituraArchivosPg::nuevo(pool.clone()),
            AlmacenEnDisco::nuevo(dir.clone()),
            tope_de_pagina(),
        )),
        leer: Arc::new(ServicioConsultasArchivos::nuevo(
            LecturaArchivosPg::nuevo(pool.clone()),
            AlmacenEnDisco::nuevo(dir.clone()),
        )),
    }))
}

/// La clave de la marca de prueba: la de `config` o, sin ella, una al azar por proceso (las marcas no sirven tras reiniciar).
fn clave_prueba(c: &Captacion) -> Vec<u8> {
    match &c.clave_prueba {
        Some(k) => k.as_bytes().to_vec(),
        None => {
            tracing::warn!(
                "sin CRM_CLAVE_MARCA_PRUEBA: la marca de prueba usa una clave al azar de este proceso"
            );
            let mut k = Uuid::now_v7().as_bytes().to_vec();
            k.extend_from_slice(Uuid::now_v7().as_bytes());
            k
        }
    }
}

type ComandosDeCampanas = ServicioComandosCampanas<
    EscrituraCampanasPg,
    LecturaCampanasPg,
    campanas_outbound::EmpresasPorApi<ConsultasDeEmpresas>,
    campanas_outbound::MarcasVisiblesDeUsuarios<PersonasConMarcas>,
    Productos,
    Anuncios,
    PaginasEnArchivos,
    EntornoDelSistema,
>;
type Generador = generador_application::Servicio<
    generador_outbound::Servicios<
        ComandosDeCampanas,
        LecturaAnunciosPg,
        eventos_outbound::LecturaEventosPg,
        ia_outbound::EscrituraTrabajosPg,
        PersonasConMarcas,
        ServicioConsultasVentas<LecturaVentasPg>,
        crate::ConsultasDeMarcas,
        LeerArchivos,
        GuardarArchivos,
        EscrituraAnunciosPg,
    >,
>;

/// Reutiliza los puertos del generador una vez compuestas las campañas, sin que un módulo dependa del otro.
struct MaterialDelKit(Arc<Generador>);

impl campanas_application::disenos::MaterialDiseno for MaterialDelKit {
    /// La verificación no encola trabajo ni expone su selección al navegador.
    async fn material(
        &self,
        actor: &kernel::Actor,
        empresa: EmpresaId,
        campana: kernel::CampanaId,
        trabajo: Uuid,
        generar: bool,
    ) -> Result<String, campanas_application::ErrorDeCampanas> {
        use campanas_application::ErrorDeCampanas;
        use generador_application::{Destino, Error, Puertos};
        let destino = Destino {
            empresa,
            campana: campana.valor(),
        };
        let error = |e| match e {
            Error::Almacen(a) => ErrorDeCampanas::Almacen(a),
            Error::SinPermiso => ErrorDeCampanas::SinPermiso,
            _ => ErrorDeCampanas::Version,
        };
        let puertos = &self.0.0;
        let anterior = puertos.ver(destino, trabajo).await.map_err(error)?;
        let actual = puertos
            .material(actor, destino, Some(&anterior.seleccion), generar)
            .await
            .map_err(error)?;
        Ok(actual.contexto.to_string())
    }
}

/// Lo que la 024 suma a la aplicación.
pub struct Campanas {
    pub trabajos_meta: Vec<JoinHandle<()>>,
    pub generador: Option<Arc<Generador>>,
    pub protegidas: Router,
    pub publicas: Router,
    pub(crate) publico: Arc<Publico>,
    /// El receptor, para el trabajador de la cola de salida.
    pub receptor: Arc<Receptor>,
}

/// Arma anuncios, campañas y el receptor sobre el pool y las API de empresas, usuarios, ventas, seguimiento y chats.
pub fn servicios_de_campanas(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    (seguimiento, lectura): (&Arc<ComandosDeSeguimiento>, &Arc<crate::ConsultasDeSeguimiento>),
    mensajeria: &Arc<MensajeriaDeChats>,
    inscripciones: &Arc<crate::eventos::ComandosDeInscripcionesArmados>,
    dir_archivos: Option<&PathBuf>,
    (config, apagado): (&Captacion, Option<&watch::Receiver<bool>>),
) -> Result<Campanas, identidad_outbound::ErrorConfig> {
    let marcas_anuncios = || anuncios_outbound::MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas));
    let consultas_anuncios = Arc::new(ServicioConsultasAnuncios::nuevo(
        LecturaAnunciosPg::nuevo(pool.clone()),
        anuncios_outbound::EmpresasPorApi(Arc::clone(empresas)),
        marcas_anuncios(),
    ));
    let comandos_anuncios: Arc<ComandosDeAnuncios> = Arc::new(ServicioComandosAnuncios::nuevo(
        EscrituraAnunciosPg::nuevo(pool.clone()),
        LecturaAnunciosPg::nuevo(pool.clone()),
        anuncios_outbound::EmpresasPorApi(Arc::clone(empresas)),
        marcas_anuncios(),
    ));
    let ventas = Arc::new(ServicioConsultasVentas::nuevo(LecturaVentasPg::nuevo(
        pool.clone(),
    )));
    let productos = || {
        ProductosPorApi(
            Arc::clone(&ventas),
            eventos_outbound::LecturaEventosPg::nuevo(pool.clone()),
        )
    };
    let anuncios = || -> Anuncios { AnunciosPorApi(Arc::clone(&consultas_anuncios)) };
    let empresas_c = || campanas_outbound::EmpresasPorApi(Arc::clone(empresas));
    let marcas_c = || campanas_outbound::MarcasVisiblesDeUsuarios(personas_con_marcas(pool, empresas));
    let clave = clave_prueba(config);
    let comandos_campanas = Arc::new(ServicioComandosCampanas(PuertosComandos {
        guardar: EscrituraCampanasPg::nuevo(pool.clone())
            .con_avisos(|tx, empresa| Box::pin(webhooks_outbound::reprocesar_en(tx, empresa))),
        leer: LecturaCampanasPg::nuevo(pool.clone()),
        empresas: empresas_c(),
        marcas: marcas_c(),
        productos: productos(),
        anuncios: anuncios(),
        archivos: paginas(pool, dir_archivos),
        entorno: EntornoDelSistema,
        clave_prueba: clave.clone(),
    }));
    let consultas_campanas = Arc::new(ServicioConsultasCampanas {
        archivos: paginas(pool, dir_archivos),
        atribucion: campanas_outbound::AtribucionPorApi(Arc::clone(lectura)),
        leer: LecturaCampanasPg::nuevo(pool.clone()),
        empresas: empresas_c(),
        marcas: marcas_c(),
        productos: productos(),
        anuncios: anuncios(),
    });
    let publico = Arc::new(ServicioPublico {
        anuncios: anuncios(),
        empresas: empresas_c(),
        guardar: EscrituraCampanasPg::nuevo(pool.clone()),
        leer: LecturaCampanasPg::nuevo(pool.clone()),
        productos: productos(),
        archivos: paginas(pool, dir_archivos),
        entorno: EntornoDelSistema,
        clave_prueba: clave,
    });
    let receptor = Arc::new(ServicioRegistro {
        campanas: CampanasPorApi(Arc::clone(&publico)),
        seguimiento: SeguimientoPorApi(Arc::clone(seguimiento)),
        inscripciones: InscripcionesPorApi(Arc::clone(inscripciones)),
        confirmaciones: ConfirmacionesPorApi(Arc::clone(mensajeria)),
        salida: SalidaPorApi(Arc::new(ColaDeSalidaPg::nuevo(pool.clone()))),
        tope: TopeDeRegistros::nuevo(ConfigTope {
            a_la_vez: config.registros_a_la_vez,
            por_minuto: config.registros_por_minuto,
        }),
    });
    let archivos_generador = paginas(pool, dir_archivos).0;
    let servicio = Arc::new(generador_application::Servicio(generador_outbound::Servicios {
        render: config
            .render
            .as_ref()
            .map(|(url, tiempo)| generador_outbound::revision::Render::nuevo(url, *tiempo))
            .transpose()
            .map_err(|e| identidad_outbound::ErrorConfig::Http(e.to_string()))?,
        imagenes: archivos_generador.as_ref().map(|p| Arc::clone(&p.guardar)),
        biblioteca: EscrituraAnunciosPg::nuevo(pool.clone()),
        archivos: archivos_generador.map(|p| p.leer),
        ventas: Arc::clone(&ventas),
        marcas: crate::ServicioConsultasMarcas::nuevo(
            crate::LecturaMarcasPg::nuevo(pool.clone()),
            crate::LecturaEmpresasPg::nuevo(pool.clone()),
        ),
        campanas: Arc::clone(&comandos_campanas),
        anuncios: LecturaAnunciosPg::nuevo(pool.clone()),
        eventos: eventos_outbound::LecturaEventosPg::nuevo(pool.clone()),
        cola: ia_outbound::EscrituraTrabajosPg::nuevo(pool.clone()),
        usuarios: Arc::new(personas_con_marcas(pool, empresas)),
        pool: pool.clone(),
    }));
    let rutas_generador = generador_inbound::rutas(Arc::clone(&servicio), config.generador_local);
    let material = MaterialDelKit(Arc::clone(&servicio));
    let generador = config.generador_local.then_some(servicio);
    let http = meta::cliente()?;
    let local = config.meta.as_ref();
    let (avisos, receptor_meta) = meta::rutas(pool, empresas, local);
    let pixeles = Arc::new(anuncios_application::ServicioPixeles {
        repo: LecturaAnunciosPg::nuevo(pool.clone()),
        destinos: meta::destinos(pool),
        guardar: EscrituraAnunciosPg::nuevo(pool.clone()),
        graph: anuncios_outbound::GraphPixel::nuevo(
            http.clone(),
            local.map(|m| m.base()).unwrap_or_default(),
            local.map(|m| m.token.clone()).unwrap_or_default(),
        ),
        empresas: anuncios_outbound::EmpresasPorApi(Arc::clone(empresas)),
        marcas: marcas_anuncios(),
    });
    let actualizar = Arc::new(campanas_application::ServicioPixel {
        paginas: campanas_outbound::PaginasPixelPg(pool.clone()),
        anuncios: campanas_outbound::PixelPorApi(Arc::clone(&pixeles)),
        empresas: empresas_c(),
        marcas: marcas_c(),
        productos: productos(),
    });
    let trabajos_meta = meta::Servicios {
        pool,
        empresas,
        seguimiento,
        publico: &publico,
        http,
    }
    .iniciar(config, apagado, Arc::clone(&actualizar));
    let controles = Arc::new(campanas_application::disenos::ComandosDisenos {
        campanas: Arc::clone(&comandos_campanas),
        material,
    });
    let protegidas = Router::new()
        .merge(avisos)
        .merge(anuncios_inbound::rutas_pixel(pixeles))
        .merge(campanas_inbound::rutas_pixel(actualizar, local.is_some()))
        .merge(rutas_generador)
        .merge(anuncios_inbound::rutas(comandos_anuncios, consultas_anuncios))
        .merge(campanas_inbound::rutas_disenos(
            Arc::clone(&controles),
            campanas_application::disenos::ConsultasDisenos {
                consultas: Arc::clone(&consultas_campanas),
                leer: campanas_outbound::HistorialPg {
                    pool: pool.clone(),
                    archivos: paginas(pool, dir_archivos).0.map(|p| p.leer),
                },
            },
        ))
        .merge(campanas_inbound::rutas(
            comandos_campanas,
            consultas_campanas,
            controles,
        ));
    let publicas = Router::new()
        .merge(receptor_meta)
        .merge(campanas_inbound::rutas_publicas(Arc::clone(&publico)))
        .merge(captacion_inbound::rutas(captacion_inbound::Receptor {
            registros: Arc::clone(&receptor),
            cabecera_ip: config
                .cabecera_ip
                .as_deref()
                .and_then(|c| HeaderName::from_bytes(c.as_bytes()).ok()),
        }));
    Ok(Campanas {
        trabajos_meta,
        generador,
        protegidas,
        publicas,
        publico,
        receptor,
    })
}

/// Cuántas filas procesó una vuelta de la cola de salida.
#[derive(Debug)]
struct VueltaDeSalida(usize);

impl Resultado for VueltaDeSalida {
    fn sin_trabajo(&self) -> bool {
        self.0 == 0
    }
}

/// Lanza el trabajador supervisado de la cola de salida (R39): repite los registros completos que quedaron a medias y purga lo
/// enviado hace más de 90 días. Apagado (`CRM_SALIDA_INTERVALO_MS=0`), `None`.
pub fn trabajador_de_salida(
    pool: &PgPool,
    receptor: Arc<Receptor>,
    intervalo: Option<Duration>,
    apagado: watch::Receiver<bool>,
) -> Option<JoinHandle<()>> {
    let intervalo = intervalo?;
    let trabajador = Arc::new(TrabajadorDeSalida {
        cola: ColaDeSalidaPg::nuevo(pool.clone()),
        procesador: RecuperarRegistros(receptor),
        config: ConfigSalida::default(),
    });
    let accion = move || {
        let t = Arc::clone(&trabajador);
        async move {
            t.una_vuelta(time::OffsetDateTime::now_utc())
                .await
                .map(VueltaDeSalida)
        }
    };
    Some(lanzar(
        accion,
        ConfigTrabajador {
            nombre: "salida",
            intervalo,
            por_vuelta: 5,
            espera_tras_error: Duration::from_secs(5),
            espera_maxima: Duration::from_secs(300),
        },
        apagado,
    ))
}

/// Usa la misma supervisión y señal de apagado de la cola de salida.
pub fn trabajador_del_generador(servicio: Arc<Generador>, apagado: watch::Receiver<bool>) -> JoinHandle<()> {
    lanzar(
        move || {
            let servicio = Arc::clone(&servicio);
            async move {
                servicio
                    .procesar()
                    .await
                    .map(|hizo| VueltaDeSalida(usize::from(hizo)))
            }
        },
        ConfigTrabajador {
            nombre: "generador",
            intervalo: Duration::from_millis(500),
            por_vuelta: 1,
            espera_tras_error: Duration::from_secs(5),
            espera_maxima: Duration::from_secs(300),
        },
        apagado,
    )
}

impl campanas_application::systeme::AnalizarSubidas for PaginasEnArchivos {
    /// Usa el mismo lector de archivos de campañas para revisión y aprobación.
    async fn analizar(
        &self,
        e: EmpresaId,
        bytes: Vec<u8>,
        tipo: String,
        juzgar: bool,
    ) -> Result<campanas_application::systeme::Inspeccion, ErrorArchivo> {
        campanas_outbound::analizar(e, bytes, tipo, juzgar).await
    }
    /// Delega la inserción y los recursos del ZIP al adaptador de salida.
    async fn montar(
        &self,
        bytes: Vec<u8>,
        tipo: String,
        m: serde_json::Value,
        ruta: String,
        dominio: bool,
    ) -> Result<Option<(Vec<u8>, String)>, ErrorArchivo> {
        campanas_outbound::montar(bytes, tipo, m, ruta, dominio).await
    }
}
