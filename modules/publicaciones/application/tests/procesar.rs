//! El trabajador: vuelve a comprobar el permiso de quien pidió, produce y cierra el trabajo según el resultado (terminado,
//! fallido o esperando cupo). Con un productor de mentira para cada camino, y de punta a punta con el arnés real.
//! Aceptación de los requisitos 6, 7, 8 y 9 de la spec 012.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod doble;

use doble::*;
use kernel::{ErrorAlmacen, Permiso, UsuarioId};
use publicaciones_application::ports::outbound::{ClavePrompt, ErrorModelo, MotivoAviso, Reloj};
use publicaciones_application::use_cases::{
    EntradaTrabajo, ErrorProducir, PedidoPublicacion, PedirPublicacion, Procesador, Producida,
    ProducirPublicacion, ResultadoProcesar, Tope,
};
use publicaciones_domain::{Estado, Formato};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

/// Un productor que devuelve lo que se le cargó y cuenta cuántas veces lo llamaron.
#[derive(Clone)]
struct ProductorFalso {
    respuesta: Arc<Mutex<Result<Producida, ErrorProducir>>>,
    llamadas: Arc<Mutex<u32>>,
}

impl ProductorFalso {
    fn con(r: Result<Producida, ErrorProducir>) -> Self {
        Self {
            respuesta: Arc::new(Mutex::new(r)),
            llamadas: Arc::default(),
        }
    }
    fn llamadas(&self) -> u32 {
        *self.llamadas.lock().unwrap()
    }
}

impl ProducirPublicacion for ProductorFalso {
    fn producir(
        &self,
        _: kernel::EmpresaId,
        _: &EntradaTrabajo,
    ) -> impl Future<Output = Result<Producida, ErrorProducir>> + Send {
        *self.llamadas.lock().unwrap() += 1;
        let r = self.respuesta.lock().unwrap().clone();
        async move { r }
    }
}

fn producida() -> Producida {
    Producida {
        publicacion: Uuid::from_u128(0x1001),
        formato: Formato::Carrusel,
        laminas: 3,
        avisos: vec!["un aviso".into()],
        pasos: 7,
        imagenes: 3,
    }
}

fn entrada_json() -> String {
    serde_json::to_string(&entrada("carrusel")).unwrap()
}

struct Montaje {
    cola: ColaMem,
    avisos: AvisosDoble,
    productor: ProductorFalso,
    procesador: Procesador<ColaMem, ActoresDoble, MarcasDoble, AvisosDoble, ProductorFalso, EntornoDoble>,
}

fn montar(actores: ActoresDoble, empresas: MarcasDoble, r: Result<Producida, ErrorProducir>) -> Montaje {
    let (cola, avisos, productor) = (ColaMem::default(), AvisosDoble::default(), ProductorFalso::con(r));
    cola.poner(EMPRESA, entrada_json());
    let procesador = Procesador::nuevo(
        cola.clone(),
        actores,
        empresas,
        avisos.clone(),
        productor.clone(),
        EntornoDoble::nuevo(0),
        Duration::from_secs(3600),
    );
    Montaje {
        cola,
        avisos,
        productor,
        procesador,
    }
}

fn con_permiso() -> ActoresDoble {
    ActoresDoble::default().con(PERSONA, actor("Marketing", EMPRESA))
}

#[tokio::test]
async fn sin_trabajos_no_hace_nada() {
    let m = montar(con_permiso(), MarcasDoble::default(), Ok(producida()));
    m.procesador.procesar_siguiente().await.unwrap();
    assert_eq!(
        m.procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::SinTrabajo
    );
}

#[tokio::test]
async fn un_trabajo_producido_se_termina_con_su_resultado() {
    let m = montar(con_permiso(), MarcasDoble::default(), Ok(producida()));
    let r = m.procesador.procesar_siguiente().await.unwrap();
    assert_eq!(
        r,
        ResultadoProcesar::Terminado {
            publicacion: Uuid::from_u128(0x1001)
        }
    );
    assert_eq!(m.cola.cierres(), ["terminado"]);
    let resultado: serde_json::Value = serde_json::from_str(&m.cola.resultados()[0]).unwrap();
    assert_eq!(resultado["laminas"], 3);
    assert_eq!(resultado["avisos"][0], "un aviso");
}

#[tokio::test]
async fn sin_cupo_el_trabajo_espera_y_se_avisa_a_coordinacion_sin_fallar() {
    let vuelve = time::OffsetDateTime::UNIX_EPOCH + time::Duration::days(30_000);
    let m = montar(
        con_permiso(),
        MarcasDoble::default(),
        Err(ErrorProducir::SinCupo {
            vuelve_en: Some(vuelve),
        }),
    );
    let r = m.procesador.procesar_siguiente().await.unwrap();
    assert_eq!(r, ResultadoProcesar::EsperaCupo { hasta: vuelve });
    assert_eq!(m.cola.cierres(), ["espera"]);
    assert_eq!(
        m.avisos.0.lock().unwrap().as_slice(),
        [MotivoAviso::SinCupo {
            vuelve_en: Some(vuelve)
        }]
    );
}

#[tokio::test]
async fn sin_cupo_y_sin_hora_espera_lo_configurado() {
    let m = montar(
        con_permiso(),
        MarcasDoble::default(),
        Err(ErrorProducir::SinCupo { vuelve_en: None }),
    );
    let ResultadoProcesar::EsperaCupo { hasta } = m.procesador.procesar_siguiente().await.unwrap() else {
        panic!("debía esperar");
    };
    assert_eq!(hasta, EntornoDoble::nuevo(0).ahora() + time::Duration::hours(1));
}

#[tokio::test]
async fn un_retry_after_de_cero_no_repite_el_pedido_antes_de_la_espera_minima() {
    // Antes, `vuelve_en = Some(ahora)` dejaba el trabajo listo ya: se repetía cada vuelta del trabajador.
    let ahora = EntornoDoble::nuevo(0).ahora();
    for vuelve_en in [
        ahora,
        ahora - time::Duration::hours(2),
        ahora + time::Duration::minutes(5),
    ] {
        let m = montar(
            con_permiso(),
            MarcasDoble::default(),
            Err(ErrorProducir::SinCupo {
                vuelve_en: Some(vuelve_en),
            }),
        );
        let ResultadoProcesar::EsperaCupo { hasta } = m.procesador.procesar_siguiente().await.unwrap() else {
            panic!("debía esperar");
        };
        assert_eq!(hasta, ahora + time::Duration::hours(1), "{vuelve_en}");
    }
}

#[tokio::test]
async fn el_trabajo_que_ya_espero_el_tope_de_veces_falla_con_limite_de_plan() {
    let sin_cupo = || Err(ErrorProducir::SinCupo { vuelve_en: None });
    // La espera número 24 todavía se permite (es la toma número 24); la toma 25 ya no.
    let m = montar(con_permiso(), MarcasDoble::default(), sin_cupo());
    m.cola.vaciar();
    m.cola.poner_en_intento(EMPRESA, entrada_json(), 24);
    assert!(matches!(
        m.procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::EsperaCupo { .. }
    ));
    m.cola.poner_en_intento(EMPRESA, entrada_json(), 25);
    let r = m.procesador.procesar_siguiente().await.unwrap();
    assert!(matches!(r, ResultadoProcesar::Fallido { .. }), "{r:?}");
    assert_eq!(m.cola.cierres(), ["espera", "fallido:LimitePlan"]);
    // Y avisa a Coordinación en las dos.
    assert_eq!(m.avisos.0.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn el_tope_de_esperas_se_configura() {
    let m = montar(
        con_permiso(),
        MarcasDoble::default(),
        Err(ErrorProducir::SinCupo { vuelve_en: None }),
    );
    m.cola.vaciar();
    let Montaje { cola, procesador, .. } = m;
    let procesador = procesador.con_tope_de_esperas(2);
    cola.poner_en_intento(EMPRESA, entrada_json(), 2);
    assert!(matches!(
        procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::EsperaCupo { .. }
    ));
    cola.poner_en_intento(EMPRESA, entrada_json(), 3);
    assert!(matches!(
        procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Fallido { .. }
    ));
    assert_eq!(cola.cierres(), ["espera", "fallido:LimitePlan"]);
}

#[tokio::test]
async fn la_sesion_vencida_falla_con_ese_motivo_y_avisa() {
    let m = montar(
        con_permiso(),
        MarcasDoble::default(),
        Err(ErrorProducir::SesionVencida),
    );
    let r = m.procesador.procesar_siguiente().await.unwrap();
    assert!(matches!(r, ResultadoProcesar::Fallido { .. }));
    assert_eq!(m.cola.cierres(), ["fallido:SesionVencida"]);
    assert_eq!(
        m.avisos.0.lock().unwrap().as_slice(),
        [MotivoAviso::SesionVencida]
    );
}

#[tokio::test]
async fn un_tope_superado_falla_con_su_motivo_de_cola() {
    let m = montar(
        con_permiso(),
        MarcasDoble::default(),
        Err(ErrorProducir::TopeSuperado(Tope::Tiempo)),
    );
    let r = m.procesador.procesar_siguiente().await.unwrap();
    assert_eq!(m.cola.cierres(), ["fallido:Tiempo"]);
    let ResultadoProcesar::Fallido { motivo } = r else {
        panic!("debía fallar")
    };
    assert!(motivo.contains("tiempo"), "{motivo}");
    assert!(m.avisos.0.lock().unwrap().is_empty());
}

#[tokio::test]
async fn un_error_del_almacen_no_cierra_el_trabajo() {
    let m = montar(
        con_permiso(),
        MarcasDoble::default(),
        Err(ErrorProducir::Almacen(ErrorAlmacen::NoDisponible)),
    );
    assert_eq!(
        m.procesador.procesar_siguiente().await.unwrap_err(),
        ErrorAlmacen::NoDisponible
    );
    assert!(m.cola.cierres().is_empty());
}

/// 54-A2: el trabajo se conecta con la publicación que la entrega creó (una sola vez) y recién entonces se cierra como terminado.
#[tokio::test]
async fn un_trabajo_producido_se_conecta_con_su_publicacion_antes_de_terminarse() {
    let m = montar(con_permiso(), MarcasDoble::default(), Ok(producida()));
    m.procesador.procesar_siguiente().await.unwrap();
    assert_eq!(
        m.cola.vinculos(),
        [(Uuid::from_u128(0xD001), producida().publicacion)]
    );
    assert_eq!(m.cola.cierres(), ["terminado"]);
}

/// 54-A3: lo que no se produjo no se conecta con nada: ni el que falla, ni el que espera cupo, ni el negado.
#[tokio::test]
async fn un_trabajo_que_no_se_produjo_no_se_conecta_con_ninguna_publicacion() {
    for r in [
        Err(ErrorProducir::SesionVencida),
        Err(ErrorProducir::SinCupo { vuelve_en: None }),
        Err(ErrorProducir::SinReglaDeRed),
    ] {
        let m = montar(con_permiso(), MarcasDoble::default(), r);
        m.procesador.procesar_siguiente().await.unwrap();
        assert!(m.cola.vinculos().is_empty());
    }
    let m = montar(ActoresDoble::default(), MarcasDoble::default(), Ok(producida()));
    assert_eq!(
        m.procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Negado
    );
    assert!(m.cola.vinculos().is_empty());
}

/// Si conectar falla porque el almacén no está, el trabajo NO se cierra (su arriendo vence y se reintenta: producir otra vez no
/// duplica la publicación y conectar es idempotente). Si la falla es interna (la publicación no existe, ya tiene otra), se
/// cierra como fallido sin reintentar.
#[tokio::test]
async fn si_no_se_puede_conectar_el_trabajo_no_se_termina() {
    let m = montar(con_permiso(), MarcasDoble::default(), Ok(producida()));
    m.cola.fallar_al_vincular(ErrorAlmacen::NoDisponible);
    assert_eq!(
        m.procesador.procesar_siguiente().await.unwrap_err(),
        ErrorAlmacen::NoDisponible
    );
    assert!(m.cola.cierres().is_empty() && m.cola.vinculos().is_empty());

    let m = montar(con_permiso(), MarcasDoble::default(), Ok(producida()));
    m.cola
        .fallar_al_vincular(ErrorAlmacen::Interno("la publicación no existe".into()));
    let r = m.procesador.procesar_siguiente().await.unwrap();
    assert!(matches!(r, ResultadoProcesar::Fallido { .. }), "{r:?}");
    assert_eq!(m.cola.cierres(), ["fallido:Otro"]);
}

#[tokio::test]
async fn una_falla_interna_del_almacen_cierra_el_trabajo_sin_reintentarlo() {
    // Antes se devolvía el error: el arriendo vencía y el trabajo se rehacía (con sus imágenes) hasta el tope de abandonos.
    let m = montar(
        con_permiso(),
        MarcasDoble::default(),
        Err(ErrorProducir::Almacen(ErrorAlmacen::Interno(
            "new row violates check constraint".into(),
        ))),
    );
    let r = m.procesador.procesar_siguiente().await.unwrap();
    assert!(matches!(r, ResultadoProcesar::Fallido { .. }), "{r:?}");
    assert_eq!(m.cola.cierres(), ["fallido:Otro"]);
    assert_eq!(m.productor.llamadas(), 1);
    // El detalle de la base no sale en el resultado.
    let ResultadoProcesar::Fallido { motivo } = r else {
        unreachable!()
    };
    assert!(!motivo.contains("constraint"), "{motivo}");
}

#[tokio::test]
async fn si_quien_pidio_ya_no_puede_falla_sin_producir() {
    for (nombre, actores, empresas) in [
        (
            "rol sin permiso",
            ActoresDoble::default().con(PERSONA, actor("Atención al cliente", EMPRESA)),
            MarcasDoble::default(),
        ),
        (
            // Aceptación: 021-R2
            // Seguridad: el Administrador le quitó `publicaciones:pedir` a su rol después de que pidió.
            "permiso quitado al rol",
            ActoresDoble::default().con(
                PERSONA,
                actor_con(
                    "Marketing",
                    EMPRESA,
                    permisos_sin("Marketing", Permiso::PublicacionesPedir),
                ),
            ),
            MarcasDoble::default(),
        ),
        (
            "persona que ya no existe",
            ActoresDoble::default(),
            MarcasDoble::default(),
        ),
        (
            "membresía suspendida",
            ActoresDoble::default().con(PERSONA, {
                let mut a = actor("Marketing", EMPRESA);
                a.membresias[0].activa = false;
                a
            }),
            MarcasDoble::default(),
        ),
        (
            "empresa suspendida",
            con_permiso(),
            MarcasDoble {
                empresa_activa: Some(false),
                ..MarcasDoble::default()
            },
        ),
        (
            "ahora es de otra empresa",
            ActoresDoble::default().con(PERSONA, actor("Marketing", OTRA_EMPRESA)),
            MarcasDoble::default(),
        ),
    ] {
        let m = montar(actores, empresas, Ok(producida()));
        assert_eq!(
            m.procesador.procesar_siguiente().await.unwrap(),
            ResultadoProcesar::Negado,
            "{nombre}"
        );
        assert_eq!(m.productor.llamadas(), 0, "{nombre}");
        assert_eq!(m.cola.cierres(), ["fallido:Otro"], "{nombre}");
    }
}

#[tokio::test]
async fn una_entrada_ilegible_falla_sin_producir() {
    let m = montar(con_permiso(), MarcasDoble::default(), Ok(producida()));
    m.procesador.procesar_siguiente().await.unwrap();
    m.cola.poner(EMPRESA, "no es json".into());
    assert!(matches!(
        m.procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Fallido { .. }
    ));
    assert_eq!(m.productor.llamadas(), 1);
    // Y una entrada de otra versión tampoco se produce.
    let mut otra = entrada("carrusel");
    otra.version = 99;
    m.cola.poner(EMPRESA, serde_json::to_string(&otra).unwrap());
    assert!(matches!(
        m.procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Fallido { .. }
    ));
    assert_eq!(m.productor.llamadas(), 1);
}

#[tokio::test]
async fn de_punta_a_punta_pedir_y_procesar_deja_la_publicacion_por_aprobar_nunca_aprobada() {
    let banco = Banco::nuevo();
    banco
        .modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)));
    for _ in 0..3 {
        banco
            .modelo
            .pintar(Ok(PNG_A.to_vec()))
            .juzgar(ClavePrompt::LaminaQa, Ok(juez_pasa()));
    }
    let cola = ColaMem::default();
    let pedir = PedirPublicacion::nuevo(
        MarcasDoble::default(),
        MarcasDoble::default(),
        cola.clone(),
        AuditoriaDoble::default(),
        EntornoDoble::nuevo(0),
        VisiblesDoble::default(),
    );
    let trabajo = pedir
        .pedir(
            &actor("Coordinación de marketing", EMPRESA),
            EMPRESA,
            PedidoPublicacion {
                marca: MARCA,
                formato: Formato::Carrusel,
                plataforma: None,
                tema: "Cómo fijar tu precio".into(),
                brief: None,
                laminas: None,
                evento: None,
                id_pedido: "p-1".into(),
            },
        )
        .await
        .unwrap();
    cola.liberar();
    let proc = Procesador::nuevo(
        cola.clone(),
        con_permiso(),
        MarcasDoble::default(),
        AvisosDoble::default(),
        banco.productor(),
        EntornoDoble::nuevo(0),
        Duration::from_secs(60),
    );
    let r = proc.procesar_siguiente().await.unwrap();
    assert!(matches!(r, ResultadoProcesar::Terminado { .. }), "{r:?}");
    assert_eq!(cola.cierres(), ["terminado"]);
    let pubs = banco.escritura.publicaciones();
    assert_eq!(pubs.len(), 1);
    assert_eq!(pubs[0].estado, Estado::PorAprobar);
    assert_eq!(pubs[0].nueva.autor, PERSONA);
    // El id de publicación es el que se reservó al pedir (y el trabajo, el que devolvió pedir), y el trabajo quedó conectado con ella.
    let reservado = serde_json::from_str::<EntradaTrabajo>(&cola.encolados()[0].entrada)
        .unwrap()
        .publicacion;
    assert_eq!(pubs[0].nueva.id.valor(), reservado);
    assert_eq!(trabajo, Uuid::from_u128(0xD100));
    assert_eq!(
        cola.vinculos(),
        [(trabajo, reservado)],
        "54-A2: el trabajo queda con su publicación"
    );
    let _ = UsuarioId::desde(PERSONA);
}

#[tokio::test]
async fn de_punta_a_punta_sin_cupo_deja_el_trabajo_esperando_sin_publicacion() {
    let banco = Banco::nuevo();
    banco
        .modelo
        .redactar(ClavePrompt::FuenteDeInvestigacion, Ok(&json_fuente(FRAGMENTO)))
        .redactar(ClavePrompt::CarruselEditorial, Ok(&json_carrusel(3)))
        .pintar(Err(ErrorModelo::SinCupo { vuelve_en: None }));
    let cola = ColaMem::default();
    cola.poner(EMPRESA, entrada_json());
    let avisos = AvisosDoble::default();
    let proc = Procesador::nuevo(
        cola.clone(),
        con_permiso(),
        MarcasDoble::default(),
        avisos.clone(),
        banco.productor(),
        EntornoDoble::nuevo(0),
        Duration::from_secs(60),
    );
    assert!(matches!(
        proc.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::EsperaCupo { .. }
    ));
    assert_eq!(cola.cierres(), ["espera"]);
    assert_eq!(avisos.0.lock().unwrap().len(), 1);
    assert!(banco.escritura.publicaciones().is_empty());
    assert_eq!(banco.modelo.total_de_llamadas(), 3);
}

// Regla 021: si el Administrador le dio `publicaciones:pedir` a Atención al cliente, su pedido se produce.
#[tokio::test]
async fn si_el_rol_gano_el_permiso_de_pedir_el_trabajo_se_produce() {
    let actores = ActoresDoble::default().con(
        PERSONA,
        actor_con(
            "Atención al cliente",
            EMPRESA,
            permisos_con("Atención al cliente", Permiso::PublicacionesPedir),
        ),
    );
    let m = montar(actores, MarcasDoble::default(), Ok(producida()));
    assert_ne!(
        m.procesador.procesar_siguiente().await.unwrap(),
        ResultadoProcesar::Negado
    );
    assert_eq!(m.productor.llamadas(), 1);
}
