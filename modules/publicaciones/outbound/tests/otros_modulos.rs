//! Los adaptadores que puentean a otros módulos, con dobles de sus traits públicos: IA, cola, archivos, empresas, usuarios y
//! el aviso por traza. Comprueban que los tipos y los errores se traducen sin perder nada y que el permiso no se decide aquí.
//! Sin base ni red.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use archivos_api::{ArchivoId, ErrorGuardarArchivo, GuardarArchivo};
use empresas_api::{
    ConsultaEmpresas, ConsultaMarcas, EstadoEmpresaPublico, EstadoMarcaPublico, MarcaPublica,
};
use ia_api::{
    ColaIa, Consumo, ErrorIa, ErrorVincular, ImagenGenerada, MotivoFallo as MotivoIa, NuevoTrabajo,
    PedidoImagen, PedidoTexto, RespuestaTexto, ServicioIa, Tarea, TrabajoId, TrabajoTomado,
    VincularPublicacion,
};
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles, Membresia, Permiso, UsuarioId};
use publicaciones_application::ports::outbound::{
    AvisarCoordinacion, ColaPedidos, ErrorGuardarImagen, ErrorModelo, EstadoDeEmpresa, GuardarImagen, Imagen,
    JuzgarImagen, LeerMarca, LeerMarcasVisibles, MotivoAviso, MotivoFallo, NuevoPedido, PedidoJuicio,
    PedidoPintura, PedidoRedaccion, PintarImagen, RedactarTexto, ResolverActor, TrabajoPedido,
};
use publicaciones_outbound::{
    ActoresDeUsuarios, AvisoPorTraza, ColaPedidosIa, EmpresasActivas, IaAdaptador, ImagenesEnArchivos,
    MarcasDeEmpresas, MarcasVisiblesDeUsuarios,
};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use usuarios_api::{ConsultaPersonas, Destinatario, PersonaConPermiso};
use uuid::Uuid;

const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(2));

// ------------------------------------------------------------------ IA

#[derive(Clone, Default)]
struct IaFalsa {
    textos: Arc<Mutex<Vec<PedidoTexto>>>,
    imagenes: Arc<Mutex<Vec<PedidoImagen>>>,
    error: Arc<Mutex<Option<ErrorIa>>>,
}

impl ServicioIa for IaFalsa {
    async fn texto(&self, _: EmpresaId, pedido: PedidoTexto) -> Result<RespuestaTexto, ErrorIa> {
        self.textos.lock().unwrap().push(pedido);
        match self.error.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => Ok(RespuestaTexto {
                texto: "{\"ok\":true}".into(),
                consumo: Consumo::default(),
            }),
        }
    }
    async fn imagen(&self, _: EmpresaId, pedido: PedidoImagen) -> Result<ImagenGenerada, ErrorIa> {
        self.imagenes.lock().unwrap().push(pedido);
        match self.error.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => Ok(ImagenGenerada {
                png: vec![7, 7],
                consumo: Consumo::default(),
            }),
        }
    }
}

fn imagen() -> Imagen {
    Imagen {
        tipo_mime: "image/png".into(),
        bytes: vec![1, 2, 3],
    }
}

#[tokio::test]
async fn redactar_usa_la_tarea_texto_y_juzgar_la_de_analisis_con_las_imagenes() {
    let ia = IaFalsa::default();
    let a = IaAdaptador::nuevo(ia.clone());
    let texto = a
        .redactar(
            EMPRESA,
            PedidoRedaccion {
                marca: Some(MARCA),
                instrucciones: "instr".into(),
                encargo: "<encargo/>".into(),
                esquema_json: Some("{}".into()),
            },
        )
        .await
        .unwrap();
    assert_eq!(texto, "{\"ok\":true}");
    a.juzgar(
        EMPRESA,
        PedidoJuicio {
            marca: Some(MARCA),
            instrucciones: "juez".into(),
            encargo: "<esperado/>".into(),
            esquema_json: None,
            imagenes: vec![imagen()],
        },
    )
    .await
    .unwrap();
    let pedidos = ia.textos.lock().unwrap();
    assert_eq!(
        (
            pedidos[0].tarea,
            pedidos[0].entrada.as_str(),
            pedidos[0].imagenes.len()
        ),
        (Tarea::Texto, "<encargo/>", 0)
    );
    assert_eq!(pedidos[0].esquema_json.as_deref(), Some("{}"));
    assert_eq!(pedidos[0].marca, Some(MARCA));
    assert_eq!(
        (
            pedidos[1].tarea,
            pedidos[1].imagenes.len(),
            pedidos[1].imagenes[0].bytes.clone()
        ),
        (Tarea::Analisis, 1, vec![1, 2, 3])
    );
}

#[tokio::test]
async fn pintar_pide_la_imagen_con_sus_referencias_y_medidas_y_devuelve_el_png() {
    let ia = IaFalsa::default();
    let png = IaAdaptador::nuevo(ia.clone())
        .pintar(
            EMPRESA,
            PedidoPintura {
                marca: Some(MARCA),
                prompt: "p".into(),
                referencias: vec![imagen()],
                ancho: 1080,
                alto: 1920,
            },
        )
        .await
        .unwrap();
    assert_eq!(png, vec![7, 7]);
    let p = ia.imagenes.lock().unwrap()[0].clone();
    assert_eq!(
        (p.ancho, p.alto, p.referencias.len(), p.prompt.as_str()),
        (1080, 1920, 1, "p")
    );
}

#[tokio::test]
async fn los_errores_de_la_ia_llegan_al_arnes_sin_perder_el_cupo_ni_la_sesion() {
    let vuelve = OffsetDateTime::UNIX_EPOCH;
    let casos = [
        (
            ErrorIa::SinCupo {
                vuelve_en: Some(vuelve),
            },
            ErrorModelo::SinCupo {
                vuelve_en: Some(vuelve),
            },
        ),
        (ErrorIa::SesionVencida, ErrorModelo::SesionVencida),
        (ErrorIa::SinRuta, ErrorModelo::SinRuta),
        (ErrorIa::Tiempo, ErrorModelo::Tiempo),
        (ErrorIa::Proveedor, ErrorModelo::Proveedor),
        (ErrorIa::SalidaInvalida, ErrorModelo::SalidaInvalida),
        (ErrorIa::Almacen(ErrorAlmacen::NoDisponible), ErrorModelo::Almacen),
    ];
    for (entra, sale) in casos {
        let ia = IaFalsa::default();
        *ia.error.lock().unwrap() = Some(entra);
        let a = IaAdaptador::nuevo(ia);
        let pedido = || PedidoRedaccion {
            marca: None,
            instrucciones: String::new(),
            encargo: String::new(),
            esquema_json: None,
        };
        assert_eq!(a.redactar(EMPRESA, pedido()).await.unwrap_err(), sale);
        let pintar = PedidoPintura {
            marca: None,
            prompt: String::new(),
            referencias: vec![],
            ancho: 1,
            alto: 1,
        };
        assert_eq!(a.pintar(EMPRESA, pintar).await.unwrap_err(), sale);
    }
}

// ---------------------------------------------------------------- cola

#[derive(Clone, Default)]
struct ColaFalsa {
    encolados: Arc<Mutex<Vec<NuevoTrabajo>>>,
    cierres: Arc<Mutex<Vec<String>>>,
    siguiente: Arc<Mutex<Option<TrabajoTomado>>>,
    /// (empresa, trabajo, publicación) de cada vínculo pedido y el error que debe devolver, si lo hay.
    vinculos: Arc<Mutex<Vec<(EmpresaId, Uuid, Uuid)>>>,
    error_al_vincular: Arc<Mutex<Option<ErrorVincular>>>,
}

impl VincularPublicacion for ColaFalsa {
    async fn vincular_publicacion(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
        publicacion: Uuid,
    ) -> Result<(), ErrorVincular> {
        self.vinculos
            .lock()
            .unwrap()
            .push((empresa, trabajo.valor(), publicacion));
        self.error_al_vincular.lock().unwrap().clone().map_or(Ok(()), Err)
    }
}

impl ColaIa for ColaFalsa {
    async fn encolar(&self, t: NuevoTrabajo) -> Result<TrabajoId, ErrorAlmacen> {
        self.encolados.lock().unwrap().push(t);
        Ok(TrabajoId::desde(Uuid::from_u128(0xAA)))
    }
    async fn tomar_siguiente(&self) -> Result<Option<TrabajoTomado>, ErrorAlmacen> {
        Ok(self.siguiente.lock().unwrap().take())
    }
    async fn terminar(&self, t: &TrabajoTomado, r: String) -> Result<(), ErrorAlmacen> {
        self.cierres
            .lock()
            .unwrap()
            .push(format!("terminar:{}:{}:{r}", t.id.valor(), t.intento));
        Ok(())
    }
    async fn fallar(&self, t: &TrabajoTomado, m: MotivoIa) -> Result<(), ErrorAlmacen> {
        self.cierres
            .lock()
            .unwrap()
            .push(format!("fallar:{}:{m:?}", t.intento));
        Ok(())
    }
    async fn esperar_cupo(&self, t: &TrabajoTomado, h: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        self.cierres
            .lock()
            .unwrap()
            .push(format!("esperar:{}:{}", t.intento, h.unix_timestamp()));
        Ok(())
    }
}

#[tokio::test]
async fn encolar_pasa_la_clave_y_devuelve_el_id_del_trabajo() {
    let cola = ColaFalsa::default();
    let id = ColaPedidosIa::nuevo(cola.clone())
        .encolar(NuevoPedido {
            empresa: EMPRESA,
            clave: "publicacion:p1".into(),
            entrada: "{}".into(),
        })
        .await
        .unwrap();
    assert_eq!(id, Uuid::from_u128(0xAA));
    let t = cola.encolados.lock().unwrap()[0].clone();
    assert_eq!(
        (t.clave.as_str(), t.tarea, t.empresa),
        ("publicacion:p1", Tarea::Texto, EMPRESA)
    );
}

/// 54-A2: conectar pasa la empresa, el trabajo y la publicación a la API de IA. Los errores de «no existe» o «ya conectada» son
/// internos (no se arreglan repitiendo); el almacén caído se devuelve tal cual para que el trabajo se reintente.
#[tokio::test]
async fn vincular_pasa_el_trabajo_y_la_publicacion_a_ia_y_traduce_sus_errores() {
    let cola = ColaFalsa::default();
    let a = ColaPedidosIa::nuevo(cola.clone());
    let t = TrabajoPedido {
        id: Uuid::from_u128(5),
        empresa: EMPRESA,
        entrada: String::new(),
        intento: 1,
    };
    a.vincular(&t, Uuid::from_u128(77)).await.unwrap();
    assert_eq!(
        cola.vinculos.lock().unwrap().clone(),
        [(EMPRESA, Uuid::from_u128(5), Uuid::from_u128(77))]
    );
    for (entra, sale) in [
        (
            ErrorVincular::Almacen(ErrorAlmacen::NoDisponible),
            ErrorAlmacen::NoDisponible,
        ),
        (
            ErrorVincular::TrabajoNoExiste,
            ErrorAlmacen::Interno(String::new()),
        ),
        (ErrorVincular::YaVinculado, ErrorAlmacen::Interno(String::new())),
        (
            ErrorVincular::PublicacionNoExiste,
            ErrorAlmacen::Interno(String::new()),
        ),
    ] {
        *cola.error_al_vincular.lock().unwrap() = Some(entra);
        let e = a.vincular(&t, Uuid::from_u128(77)).await.unwrap_err();
        match sale {
            ErrorAlmacen::Interno(_) => assert!(matches!(e, ErrorAlmacen::Interno(_)), "{e:?}"),
            otro => assert_eq!(e, otro),
        }
    }
}

#[tokio::test]
async fn tomar_y_cerrar_conserva_el_intento_que_hace_de_candado() {
    let cola = ColaFalsa::default();
    *cola.siguiente.lock().unwrap() = Some(TrabajoTomado {
        id: TrabajoId::desde(Uuid::from_u128(5)),
        empresa: EMPRESA,
        entrada: "e".into(),
        intento: 4,
    });
    let a = ColaPedidosIa::nuevo(cola.clone());
    let t: TrabajoPedido = a.tomar_siguiente().await.unwrap().unwrap();
    assert_eq!(
        (t.id, t.intento, t.entrada.as_str()),
        (Uuid::from_u128(5), 4, "e")
    );
    assert!(a.tomar_siguiente().await.unwrap().is_none());
    a.terminar(&t, "{}".into()).await.unwrap();
    a.fallar(&t, MotivoFallo::SesionVencida).await.unwrap();
    a.esperar_cupo(&t, OffsetDateTime::UNIX_EPOCH).await.unwrap();
    let cierres = cola.cierres.lock().unwrap().clone();
    assert_eq!(
        cierres,
        [
            format!("terminar:{}:4:{{}}", Uuid::from_u128(5)),
            "fallar:4:SesionVencida".to_owned(),
            "esperar:4:0".to_owned()
        ]
    );
}

#[tokio::test]
async fn cada_motivo_de_fallo_tiene_el_suyo_en_la_cola_de_ia() {
    let cola = ColaFalsa::default();
    let a = ColaPedidosIa::nuevo(cola.clone());
    let t = TrabajoPedido {
        id: Uuid::nil(),
        empresa: EMPRESA,
        entrada: String::new(),
        intento: 1,
    };
    for m in [
        MotivoFallo::SesionVencida,
        MotivoFallo::LimitePlan,
        MotivoFallo::ModeloNoDisponible,
        MotivoFallo::Tiempo,
        MotivoFallo::Otro,
    ] {
        a.fallar(&t, m).await.unwrap();
    }
    assert_eq!(
        cola.cierres.lock().unwrap().clone(),
        [
            "fallar:1:SesionVencida",
            "fallar:1:LimitePlan",
            "fallar:1:ModeloNoDisponible",
            "fallar:1:Tiempo",
            "fallar:1:Otro"
        ]
    );
}

// ------------------------------------------------------------ archivos

struct ArchivosFalsos(Result<ArchivoId, ErrorGuardarArchivo>);

impl GuardarArchivo for ArchivosFalsos {
    async fn guardar(
        &self,
        _: EmpresaId,
        _: Vec<u8>,
        _: &str,
        _: Option<Uuid>,
    ) -> Result<ArchivoId, ErrorGuardarArchivo> {
        self.0.clone()
    }
}

#[tokio::test]
async fn guardar_imagen_devuelve_el_id_y_traduce_los_errores() {
    let ok = ImagenesEnArchivos(ArchivosFalsos(Ok(ArchivoId::desde(Uuid::from_u128(3)))));
    assert_eq!(
        ok.guardar(EMPRESA, vec![1], "image/png", None).await.unwrap(),
        Uuid::from_u128(3)
    );
    let casos = [
        (
            ErrorGuardarArchivo::Invalido("vacío".into()),
            ErrorGuardarImagen::Invalida("vacío".into()),
        ),
        (
            ErrorGuardarArchivo::EmpresaNoExiste,
            ErrorGuardarImagen::EmpresaNoExiste,
        ),
        (
            ErrorGuardarArchivo::PersonaNoExiste,
            ErrorGuardarImagen::PersonaNoExiste,
        ),
        (
            ErrorGuardarArchivo::Almacen(ErrorAlmacen::NoDisponible),
            ErrorGuardarImagen::Almacen(ErrorAlmacen::NoDisponible),
        ),
    ];
    for (entra, sale) in casos {
        let a = ImagenesEnArchivos(ArchivosFalsos(Err(entra)));
        assert_eq!(
            a.guardar(EMPRESA, vec![1], "image/png", None).await.unwrap_err(),
            sale
        );
    }
}

// ------------------------------------------------------------ empresas

struct MarcasFalsas(Option<MarcaPublica>);

impl ConsultaMarcas for MarcasFalsas {
    async fn marca(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<MarcaPublica>, ErrorAlmacen> {
        Ok(self.0.clone().filter(|m| empresa == EMPRESA && m.id == id))
    }
    async fn marcas_activas(&self, _: EmpresaId) -> Result<Vec<MarcaPublica>, ErrorAlmacen> {
        Ok(vec![])
    }
}

fn marca_publica(estado: EstadoMarcaPublico) -> MarcaPublica {
    MarcaPublica {
        id: MARCA,
        nombre: "Escuela Renaser".into(),
        nombre_corto: "Escuela".into(),
        color: "#c8102e".into(),
        hashtag: Some("#EscuelaRenaser".into()),
        plantilla_render: Some("escuela_renaser".into()),
        estado,
    }
}

#[tokio::test]
async fn la_marca_trae_su_hashtag_su_plantilla_y_si_esta_activa() {
    let a = MarcasDeEmpresas(MarcasFalsas(Some(marca_publica(EstadoMarcaPublico::Activa))));
    let m = a.marca(EMPRESA, MARCA).await.unwrap().unwrap();
    assert_eq!(
        (
            m.hashtag.as_deref(),
            m.plantilla_render.as_deref(),
            m.activa,
            m.nombre_corto.as_str()
        ),
        (Some("#EscuelaRenaser"), Some("escuela_renaser"), true, "Escuela")
    );
    let archivada = MarcasDeEmpresas(MarcasFalsas(Some(marca_publica(EstadoMarcaPublico::Archivada))));
    assert!(!archivada.marca(EMPRESA, MARCA).await.unwrap().unwrap().activa);
}

#[tokio::test]
async fn la_marca_de_otra_empresa_o_inexistente_no_aparece() {
    let a = MarcasDeEmpresas(MarcasFalsas(Some(marca_publica(EstadoMarcaPublico::Activa))));
    let otra = EmpresaId::desde(Uuid::from_u128(77));
    assert!(a.marca(otra, MARCA).await.unwrap().is_none());
    assert!(
        a.marca(EMPRESA, MarcaId::desde(Uuid::from_u128(88)))
            .await
            .unwrap()
            .is_none()
    );
}

struct EmpresasFalsas(Option<EstadoEmpresaPublico>);

impl ConsultaEmpresas for EmpresasFalsas {
    async fn estado(&self, _: EmpresaId) -> Result<Option<EstadoEmpresaPublico>, ErrorAlmacen> {
        Ok(self.0)
    }
    async fn ids(&self, _: Option<EmpresaId>, _: Limite) -> Result<Vec<EmpresaId>, ErrorAlmacen> {
        Ok(vec![])
    }
    async fn nombre(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
        Ok(None)
    }
    /// Publicaciones no cuenta «hoy»: el doble no tiene zona horaria.
    async fn zona_horaria(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
        Ok(None)
    }
}

#[tokio::test]
async fn la_empresa_activa_suspendida_o_inexistente() {
    for (estado, esperado) in [
        (Some(EstadoEmpresaPublico::Activa), Some(true)),
        (Some(EstadoEmpresaPublico::Suspendida), Some(false)),
        (None, None),
    ] {
        assert_eq!(
            EmpresasActivas(EmpresasFalsas(estado))
                .esta_activa(EMPRESA)
                .await
                .unwrap(),
            esperado
        );
    }
}

// ------------------------------------------------------------ usuarios

struct PersonasFalsas(Vec<Membresia>);

impl ConsultaPersonas for PersonasFalsas {
    async fn por_correo(&self, _: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        Ok(None)
    }
    async fn membresias(&self, _: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        Ok(self.0.clone())
    }
    /// Publicaciones no pasa chats a nadie: el doble no devuelve a nadie.
    async fn con_permiso(&self, _: EmpresaId, _: Permiso) -> Result<Vec<PersonaConPermiso>, ErrorAlmacen> {
        Ok(Vec::new())
    }

    /// Publicaciones no avisa por rol: el doble no devuelve a nadie.
    async fn miembros_con_rol(&self, _: EmpresaId, _: &str) -> Result<Vec<Destinatario>, ErrorAlmacen> {
        Ok(Vec::new())
    }
    /// Estas pruebas no restringen marcas: el doble dice que ve todas.
    async fn marcas_visibles(&self, _: EmpresaId, _: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
        Ok(MarcasVisibles::Todas)
    }
}

/// Un módulo de usuarios que responde siempre las mismas marcas visibles.
struct PersonasConMarcas(MarcasVisibles);

impl ConsultaPersonas for PersonasConMarcas {
    async fn por_correo(&self, _: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        Ok(None)
    }
    async fn membresias(&self, _: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        Ok(Vec::new())
    }
    async fn con_permiso(&self, _: EmpresaId, _: Permiso) -> Result<Vec<PersonaConPermiso>, ErrorAlmacen> {
        Ok(Vec::new())
    }
    async fn miembros_con_rol(&self, _: EmpresaId, _: &str) -> Result<Vec<Destinatario>, ErrorAlmacen> {
        Ok(Vec::new())
    }
    async fn marcas_visibles(&self, _: EmpresaId, _: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
        Ok(self.0.clone())
    }
}

// Aceptación: 019-R2
#[tokio::test]
async fn las_marcas_visibles_son_las_que_dice_la_api_de_usuarios() {
    let persona = UsuarioId::desde(Uuid::from_u128(7));
    for dicho in [
        MarcasVisibles::Todas,
        MarcasVisibles::Solo(vec![MARCA]),
        MarcasVisibles::Solo(vec![]),
    ] {
        let adaptador = MarcasVisiblesDeUsuarios(PersonasConMarcas(dicho.clone()));
        assert_eq!(adaptador.marcas_visibles(EMPRESA, persona).await.unwrap(), dicho);
    }
}

/// Los permisos de publicaciones con los que nace cada rol base, y solo esos: el kernel decide con `actor.puede` y el
/// reparto inicial completo ya lo prueba `usuarios`. Atención al cliente no pide ni ve publicaciones.
fn permisos_de(rol: &str) -> Vec<Permiso> {
    match rol {
        "Marketing" | "Coordinación de marketing" | "Gerencia" | "Administrador" => {
            vec![Permiso::PublicacionesPedir, Permiso::PublicacionesVer]
        }
        _ => Vec::new(),
    }
}

#[tokio::test]
async fn el_actor_se_arma_con_las_membresias_de_hoy_y_el_permiso_lo_decide_el_kernel() {
    let usuario = Uuid::from_u128(0xC1);
    let membresia = |rol: &str, activa| Membresia {
        empresa: EMPRESA,
        rol: rol.into(),
        permisos: permisos_de(rol),
        marcas: None,
        activa,
    };
    let actor = ActoresDeUsuarios(PersonasFalsas(vec![membresia("Marketing", true)]))
        .actor_de(usuario)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(actor.usuario.map(UsuarioId::valor), Some(usuario));
    assert!(!actor.admin_plataforma);
    assert_eq!(
        actor.puede(EMPRESA, Permiso::PublicacionesPedir, true),
        kernel::Acceso::Permitido
    );
    // Con la membresía suspendida o con otro rol, el mismo adaptador da un actor sin permiso.
    let suspendida = ActoresDeUsuarios(PersonasFalsas(vec![membresia("Marketing", false)]))
        .actor_de(usuario)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        suspendida.puede(EMPRESA, Permiso::PublicacionesPedir, true),
        kernel::Acceso::Oculto
    );
    let atencion = ActoresDeUsuarios(PersonasFalsas(vec![membresia("Atención al cliente", true)]))
        .actor_de(usuario)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        atencion.puede(EMPRESA, Permiso::PublicacionesPedir, true),
        kernel::Acceso::SinPermiso
    );
}

#[tokio::test]
async fn el_aviso_a_coordinacion_solo_traza_y_no_falla() {
    AvisoPorTraza
        .avisar(EMPRESA, MotivoAviso::SesionVencida)
        .await
        .unwrap();
    AvisoPorTraza
        .avisar(EMPRESA, MotivoAviso::SinCupo { vuelve_en: None })
        .await
        .unwrap();
}

// ---------------------------------------------------------- biblioteca

use ia_api::{BibliotecaIa, FragmentoEncontrado};
use publicaciones_application::ports::outbound::BuscarFuentes;
use publicaciones_outbound::FuentesDeBiblioteca;

/// Lo que se le preguntó a la biblioteca: para quién, marca, consulta y límite.
type Consulta = (UsuarioId, Option<MarcaId>, String, u16);

/// La persona que pidió la publicación: la biblioteca filtra por su rol (spec 025).
const QUIEN_PIDE: UsuarioId = UsuarioId::desde(Uuid::from_u128(0x9e));

#[derive(Clone, Default)]
struct BibliotecaFalsa {
    consultas: Arc<Mutex<Vec<Consulta>>>,
    usados: Arc<Mutex<Vec<(MarcaId, Uuid)>>>,
}

impl BibliotecaIa for BibliotecaFalsa {
    async fn buscar(
        &self,
        _: EmpresaId,
        destinatario: UsuarioId,
        marca: Option<MarcaId>,
        consulta: &str,
        limite: u16,
    ) -> Result<Vec<FragmentoEncontrado>, ErrorAlmacen> {
        self.consultas
            .lock()
            .unwrap()
            .push((destinatario, marca, consulta.to_owned(), limite));
        Ok(vec![FragmentoEncontrado {
            documento: Uuid::from_u128(0xD0C),
            orden: 7,
            titulo: "Clase de precios".into(),
            texto: "Tu precio dice quién eres".into(),
        }])
    }
    async fn marcar_usado(&self, _: EmpresaId, marca: MarcaId, documento: Uuid) -> Result<(), ErrorAlmacen> {
        self.usados.lock().unwrap().push((marca, documento));
        Ok(())
    }
}

#[tokio::test]
async fn buscar_arma_la_consulta_con_tema_y_brief_en_la_marca_y_traduce_los_fragmentos() {
    let b = BibliotecaFalsa::default();
    let a = FuentesDeBiblioteca::nuevo(b.clone());
    let candidatas = a
        .buscar(
            EMPRESA,
            QUIEN_PIDE,
            MARCA,
            " Cómo fijar tu precio ",
            Some("  para emprendedores "),
        )
        .await
        .unwrap();
    assert_eq!(
        b.consultas.lock().unwrap().as_slice(),
        [(
            QUIEN_PIDE,
            Some(MARCA),
            "Cómo fijar tu precio para emprendedores".to_owned(),
            10
        )]
    );
    assert_eq!(candidatas.len(), 1);
    let c = &candidatas[0];
    assert_eq!(
        (
            c.fuente_id.as_str(),
            c.fragmento,
            c.titulo.as_str(),
            c.contenido.as_str()
        ),
        (
            Uuid::from_u128(0xD0C).to_string().as_str(),
            7,
            "Clase de precios",
            "Tu precio dice quién eres"
        )
    );
    // Sin brief, la consulta es solo el tema.
    a.buscar(EMPRESA, QUIEN_PIDE, MARCA, "Precios", None)
        .await
        .unwrap();
    assert_eq!(b.consultas.lock().unwrap()[1].2, "Precios");
}

#[tokio::test]
async fn marcar_usada_llega_a_la_biblioteca_con_la_marca_y_el_documento() {
    let b = BibliotecaFalsa::default();
    let a = FuentesDeBiblioteca::nuevo(b.clone());
    a.marcar_usada(EMPRESA, MARCA, &Uuid::from_u128(0xD0C).to_string())
        .await
        .unwrap();
    assert_eq!(
        b.usados.lock().unwrap().as_slice(),
        [(MARCA, Uuid::from_u128(0xD0C))]
    );
    // Un id que no es un documento no llega a la biblioteca y es un error interno.
    let e = a.marcar_usada(EMPRESA, MARCA, "no-es-un-uuid").await.unwrap_err();
    assert!(matches!(e, ErrorAlmacen::Interno(_)));
    assert_eq!(b.usados.lock().unwrap().len(), 1);
}
