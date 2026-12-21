//! El ejecutor de IA con dobles de todos los puertos: ruta de la marca antes que la de la empresa, el respaldo apagado que
//! nunca se usa solo, sin cupo que no llama, sesión vencida, registro de consumo y un turno por conexión (spec 012, T4).
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{
    CONSUMO_BUENO, Ejecuciones, Mundo, Proveedores, RelojFijo, Turnos, clave_api, conexion, empresa, inicio,
    marca, suscripcion,
};
use ia_api::{ConsultaRutasIa, Consumo, ErrorIa, PedidoImagen, PedidoTexto, ServicioIa, Tarea};
use ia_application::{EjecutorIa, ErrorProveedor, ResultadoEjecucion};
use ia_domain::{EstadoConexion, Metodo, MotivoFallo, Orden, TareaIa};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use time::Duration as Dur;

type Ejecutor = EjecutorIa<Mundo, Mundo, Ejecuciones, Turnos, Proveedores, Proveedores, RelojFijo>;

struct Banco {
    ejecutor: Arc<Ejecutor>,
    mundo: Mundo,
    ejecuciones: Ejecuciones,
    proveedores: Proveedores,
    reloj: RelojFijo,
}

/// Arma el ejecutor sobre `mundo` con proveedores que tardan `demora`.
fn banco(mundo: Mundo, demora: Duration) -> Banco {
    let (ejecuciones, proveedores, reloj) = (
        Ejecuciones::default(),
        Proveedores::con_demora(demora),
        RelojFijo::default(),
    );
    let ejecutor = EjecutorIa::nuevo(
        mundo.clone(),
        mundo.clone(),
        ejecuciones.clone(),
        Turnos::default(),
        proveedores.clone(),
        proveedores.clone(),
        reloj.clone(),
    );
    Banco {
        ejecutor: Arc::new(ejecutor),
        mundo,
        ejecuciones,
        proveedores,
        reloj,
    }
}

fn pedido(marca: Option<kernel::MarcaId>) -> PedidoTexto {
    PedidoTexto {
        marca,
        tarea: Tarea::Texto,
        instrucciones: "redacta".into(),
        entrada: "{}".into(),
        esquema_json: None,
        imagenes: vec![],
    }
}

fn pedido_imagen() -> PedidoImagen {
    PedidoImagen {
        marca: None,
        prompt: "un flyer".into(),
        referencias: vec![],
        ancho: 1088,
        alto: 1360,
    }
}

/// Una ruta de texto de la empresa con su principal (suscripción 1) y, si se pide, un respaldo.
fn mundo_texto(respaldo: Option<ia_application::ConexionVista>) -> Mundo {
    let m = Mundo::default().ruta(TareaIa::Texto, None, Orden::Principal, "gpt-5.5", suscripcion(1));
    match respaldo {
        Some(c) => m.ruta(TareaIa::Texto, None, Orden::Respaldo, "gpt-5.5-api", c),
        None => m,
    }
}

/// El adaptador de OpenAI jamás debe recibir la referencia de una clave de otro proveedor.
struct SoloOpenai;

impl ia_application::ProveedorEmbeddings for SoloOpenai {
    /// Una llamada indica que el ejecutor dejó pasar una ruta incompatible.
    async fn embeber(
        &self,
        _: &ia_application::Destino,
        _: &[String],
    ) -> Result<ia_application::VectoresCalculados, ErrorProveedor> {
        Err(ErrorProveedor::Proveedor)
    }
}

#[tokio::test]
async fn una_clave_ajena_no_llega_al_adaptador_de_vectores_de_openai() {
    // Seguridad: ni siquiera se abre una ejecución si la clave corresponde a otro proveedor.
    let mut ajena = clave_api(1);
    ajena.proveedor = ia_domain::Proveedor::Deepseek;
    let mundo = Mundo::default().ruta(TareaIa::Embeddings, None, Orden::Principal, "m", ajena);
    let b = banco(mundo, Duration::ZERO);
    let resultado = b
        .ejecutor
        .embeber(&SoloOpenai, empresa(), None, &["texto".into()])
        .await;
    assert_eq!(resultado.unwrap_err(), ErrorIa::SinRuta);
    assert!(b.ejecuciones.abiertas.lock().unwrap().is_empty());
}

#[tokio::test]
async fn la_ruta_de_la_marca_se_usa_antes_que_la_de_la_empresa() {
    let mundo = mundo_texto(None).ruta(
        TareaIa::Texto,
        Some(marca(7)),
        Orden::Principal,
        "modelo-marca",
        suscripcion(2),
    );
    let b = banco(mundo, Duration::ZERO);
    let r = b.ejecutor.texto(empresa(), pedido(Some(marca(7)))).await.unwrap();
    assert_eq!(r.texto, "texto de modelo-marca");
    assert_eq!((b.proveedores.llamadas_a(2), b.proveedores.llamadas_a(1)), (1, 0));
    // Otra marca (sin ruta propia) usa la de la empresa.
    let r = b.ejecutor.texto(empresa(), pedido(Some(marca(8)))).await.unwrap();
    assert_eq!(r.texto, "texto de gpt-5.5");
}

#[tokio::test]
async fn el_respaldo_apagado_nunca_se_usa_cuando_se_acaba_el_cupo() {
    // Respaldo: la clave de API, por vincular (apagada).
    let apagada = conexion(2, Metodo::ClaveApi, EstadoConexion::PorVincular, None);
    let b = banco(mundo_texto(Some(apagada)), Duration::ZERO);
    let hasta = inicio() + Dur::hours(3);
    b.proveedores.guion(
        1,
        Err(ErrorProveedor::SinCupo {
            vuelve_en: Some(hasta),
        }),
    );

    let e = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err();
    assert_eq!(
        e,
        ErrorIa::SinCupo {
            vuelve_en: Some(hasta)
        }
    );
    // La suscripción quedó sin cupo hasta esa hora y la clave de API no recibió ninguna llamada.
    let c = b.mundo.conexion(1);
    assert_eq!(
        (c.estado, c.cupo_vuelve_en),
        (EstadoConexion::SinCupo, Some(hasta))
    );
    assert_eq!(b.proveedores.llamadas_a(2), 0);
    assert_eq!(b.proveedores.llamadas_a(1), 1);
}

#[tokio::test]
async fn sin_cupo_conocido_no_llama_y_no_pasa_a_la_clave_aunque_este_apagada() {
    let hasta = inicio() + Dur::hours(1);
    let mundo = Mundo::default()
        .ruta(
            TareaIa::Texto,
            None,
            Orden::Principal,
            "m",
            conexion(1, Metodo::Siwc, EstadoConexion::SinCupo, Some(hasta)),
        )
        .ruta(
            TareaIa::Texto,
            None,
            Orden::Respaldo,
            "m2",
            conexion(2, Metodo::ClaveApi, EstadoConexion::Revocada, None),
        );
    let b = banco(mundo, Duration::ZERO);
    let e = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err();
    assert_eq!(
        e,
        ErrorIa::SinCupo {
            vuelve_en: Some(hasta)
        }
    );
    assert!(b.proveedores.llamadas.lock().unwrap().is_empty());
    assert!(b.ejecuciones.abiertas.lock().unwrap().is_empty());
}

#[tokio::test]
async fn el_respaldo_activo_si_se_usa_cuando_se_acaba_el_cupo() {
    let b = banco(mundo_texto(Some(clave_api(2))), Duration::ZERO);
    b.proveedores
        .guion(1, Err(ErrorProveedor::SinCupo { vuelve_en: None }));
    let r = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap();
    assert_eq!(r.texto, "texto de gpt-5.5-api");
    assert_eq!((b.proveedores.llamadas_a(1), b.proveedores.llamadas_a(2)), (1, 1));
    // Sin hora del proveedor, la suscripción espera la hora por defecto (una hora).
    let c = b.mundo.conexion(1);
    assert_eq!(
        (c.estado, c.cupo_vuelve_en),
        (EstadoConexion::SinCupo, Some(inicio() + Dur::hours(1)))
    );
    // La clave de API sí cobra: su costo queda registrado.
    let cierres = b.ejecuciones.cierres.lock().unwrap();
    assert_eq!(cierres.len(), 2);
    assert_eq!(
        cierres[0].resultado,
        ResultadoEjecucion::Fallida(MotivoFallo::LimitePlan)
    );
    assert_eq!(cierres[1].resultado, ResultadoEjecucion::Terminada);
    assert_eq!(cierres[1].costo_usd, Some(0.5));
}

#[tokio::test]
async fn cuando_pasa_la_hora_de_vuelta_se_reintenta_y_la_conexion_queda_activa() {
    let hasta = inicio() + Dur::minutes(30);
    let mundo = Mundo::default().ruta(
        TareaIa::Texto,
        None,
        Orden::Principal,
        "m",
        conexion(1, Metodo::Siwc, EstadoConexion::SinCupo, Some(hasta)),
    );
    let b = banco(mundo, Duration::ZERO);
    assert!(b.ejecutor.texto(empresa(), pedido(None)).await.is_err());
    b.reloj.avanzar(31 * 60);
    b.ejecutor.texto(empresa(), pedido(None)).await.unwrap();
    let c = b.mundo.conexion(1);
    assert_eq!((c.estado, c.cupo_vuelve_en), (EstadoConexion::Activa, None));
    assert_eq!(b.proveedores.llamadas_a(1), 1);
}

#[tokio::test]
async fn una_sesion_vencida_marca_la_conexion_y_no_vuelve_a_llamar() {
    let b = banco(mundo_texto(None), Duration::ZERO);
    b.proveedores.guion(1, Err(ErrorProveedor::SesionVencida));
    let e = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err();
    assert_eq!(e, ErrorIa::SesionVencida);
    assert_eq!(b.mundo.estado(1), EstadoConexion::Vencida);
    let cierres = b.ejecuciones.cierres.lock().unwrap().clone();
    assert_eq!(
        cierres[0].resultado,
        ResultadoEjecucion::Fallida(MotivoFallo::SesionVencida)
    );
    // Otro pedido: ya no se llama; lo reconecta una persona.
    let e = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err();
    assert_eq!(e, ErrorIa::SesionVencida);
    assert_eq!(b.proveedores.llamadas_a(1), 1);
}

#[tokio::test]
async fn se_registra_la_ejecucion_con_sus_tokens_y_sin_costo_con_la_suscripcion() {
    let b = banco(mundo_texto(None), Duration::ZERO);
    let r = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap();
    // El proveedor dijo 0,5 USD, pero con la suscripción no se cobra por uso: el costo va vacío.
    assert_eq!(
        r.consumo,
        Consumo {
            costo_usd: None,
            ..CONSUMO_BUENO
        }
    );
    let abiertas = b.ejecuciones.abiertas.lock().unwrap().clone();
    assert_eq!(abiertas.len(), 1);
    assert_eq!(
        (abiertas[0].agente, abiertas[0].modelo.as_str()),
        ("texto", "gpt-5.5")
    );
    assert_eq!(abiertas[0].conexion, comun::conexion_id(1));
    assert_eq!(abiertas[0].iniciada_en, inicio());
    let cierres = b.ejecuciones.cierres.lock().unwrap().clone();
    assert_eq!(cierres.len(), 1);
    let c = &cierres[0];
    assert_eq!(c.resultado, ResultadoEjecucion::Terminada);
    assert_eq!((c.tokens_entrada, c.tokens_salida, c.costo_usd), (120, 30, None));
    assert_eq!(c.herramienta, "modelo_texto");
}

#[tokio::test]
async fn la_imagen_va_por_su_ruta_y_se_registra_como_modelo_imagen() {
    let mundo = Mundo::default().ruta(
        TareaIa::Imagen,
        None,
        Orden::Principal,
        "gpt-image-2",
        suscripcion(3),
    );
    let b = banco(mundo, Duration::ZERO);
    let r = b.ejecutor.imagen(empresa(), pedido_imagen()).await.unwrap();
    assert_eq!(r.png.len(), 4);
    assert_eq!(b.proveedores.llamadas_a(3), 1);
    let cierres = b.ejecuciones.cierres.lock().unwrap().clone();
    assert_eq!(cierres[0].herramienta, "modelo_imagen");
    // Sin ruta de imagen para otra empresa de la prueba: no hay conexión.
    let sin_ruta = banco(mundo_texto(None), Duration::ZERO);
    assert_eq!(
        sin_ruta
            .ejecutor
            .imagen(empresa(), pedido_imagen())
            .await
            .unwrap_err(),
        ErrorIa::SinRuta
    );
}

#[tokio::test]
async fn otros_errores_del_proveedor_se_anotan_y_no_tocan_la_conexion() {
    for (error, esperado, motivo) in [
        (ErrorProveedor::Tiempo, ErrorIa::Tiempo, MotivoFallo::Tiempo),
        (ErrorProveedor::Proveedor, ErrorIa::Proveedor, MotivoFallo::Otro),
        (
            ErrorProveedor::SalidaInvalida,
            ErrorIa::SalidaInvalida,
            MotivoFallo::Otro,
        ),
    ] {
        let b = banco(mundo_texto(Some(clave_api(2))), Duration::ZERO);
        b.proveedores.guion(1, Err(error));
        assert_eq!(
            b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err(),
            esperado
        );
        assert_eq!(b.mundo.estado(1), EstadoConexion::Activa);
        // Un fallo cualquiera no manda el pedido a la clave de pago.
        assert_eq!(b.proveedores.llamadas_a(2), 0);
        let cierres = b.ejecuciones.cierres.lock().unwrap().clone();
        assert_eq!(cierres[0].resultado, ResultadoEjecucion::Fallida(motivo));
        assert!(b.mundo.cambios.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn sin_rutas_o_con_una_tarea_que_no_corresponde_no_hay_ruta() {
    let b = banco(Mundo::default(), Duration::ZERO);
    assert_eq!(
        b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err(),
        ErrorIa::SinRuta
    );
    let b = banco(mundo_texto(None), Duration::ZERO);
    let mut p = pedido(None);
    p.tarea = Tarea::Imagen;
    assert_eq!(
        b.ejecutor.texto(empresa(), p).await.unwrap_err(),
        ErrorIa::SinRuta
    );
    assert!(b.proveedores.llamadas.lock().unwrap().is_empty());
}

#[tokio::test]
async fn tiene_ruta_responde_sin_llamar_a_nadie_con_las_mismas_reglas_que_un_pedido() {
    // Solo hay ruta de texto: imagen y análisis no tienen.
    let b = banco(mundo_texto(None), Duration::ZERO);
    let (e, m) = (empresa(), Some(marca(7)));
    assert!(b.ejecutor.tiene_ruta(e, None, Tarea::Texto).await.unwrap());
    assert!(b.ejecutor.tiene_ruta(e, m, Tarea::Texto).await.unwrap());
    assert!(!b.ejecutor.tiene_ruta(e, None, Tarea::Imagen).await.unwrap());
    assert!(!b.ejecutor.tiene_ruta(e, m, Tarea::Analisis).await.unwrap());
    // Sin ninguna ruta, tampoco la de texto.
    let vacio = banco(Mundo::default(), Duration::ZERO);
    assert!(!vacio.ejecutor.tiene_ruta(e, None, Tarea::Texto).await.unwrap());
    // Una conexión solo por vincular (apagada) no cuenta.
    let apagada = Mundo::default().ruta(
        TareaIa::Imagen,
        None,
        Orden::Principal,
        "gpt-image-2",
        conexion(3, Metodo::ClaveApi, EstadoConexion::PorVincular, None),
    );
    let b2 = banco(apagada, Duration::ZERO);
    assert!(!b2.ejecutor.tiene_ruta(e, None, Tarea::Imagen).await.unwrap());
    // Preguntar no llama a ningún proveedor ni abre ejecuciones.
    for banco in [&b, &vacio, &b2] {
        assert!(banco.proveedores.llamadas.lock().unwrap().is_empty());
        assert!(banco.ejecuciones.cierres.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn tiene_ruta_cuenta_la_conexion_sin_cupo_o_vencida_porque_se_arregla_sola_o_con_una_persona() {
    let hasta = inicio() + Dur::hours(2);
    for estado in [EstadoConexion::SinCupo, EstadoConexion::Vencida] {
        let cupo = (estado == EstadoConexion::SinCupo).then_some(hasta);
        let mundo = Mundo::default().ruta(
            TareaIa::Texto,
            None,
            Orden::Principal,
            "gpt-5.5",
            conexion(1, Metodo::Siwc, estado, cupo),
        );
        let b = banco(mundo, Duration::ZERO);
        assert!(
            b.ejecutor
                .tiene_ruta(empresa(), None, Tarea::Texto)
                .await
                .unwrap(),
            "{estado:?}"
        );
    }
}

#[tokio::test]
async fn si_no_se_puede_abrir_la_ejecucion_no_se_llama_al_proveedor() {
    let b = banco(mundo_texto(None), Duration::ZERO);
    *b.ejecuciones.fallar_al_abrir.lock().unwrap() = true;
    let e = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err();
    assert!(matches!(e, ErrorIa::Almacen(_)));
    assert!(b.proveedores.llamadas.lock().unwrap().is_empty());
}

#[tokio::test]
async fn una_ruta_con_un_dato_roto_corta_el_pedido_sin_probar_el_respaldo() {
    // Principal activa pero sin referencia de secreto: el dominio no la acepta.
    let mut rota = suscripcion(1);
    rota.secreto_ref = None;
    let mundo = Mundo::default()
        .ruta(TareaIa::Texto, None, Orden::Principal, "m", rota)
        .ruta(TareaIa::Texto, None, Orden::Respaldo, "m2", clave_api(2));
    let b = banco(mundo, Duration::ZERO);
    let e = b.ejecutor.texto(empresa(), pedido(None)).await.unwrap_err();
    assert!(matches!(e, ErrorIa::Almacen(_)));
    assert!(b.proveedores.llamadas.lock().unwrap().is_empty());
}

#[tokio::test]
async fn una_conexion_atiende_un_pedido_a_la_vez_y_dos_conexiones_a_la_par() {
    // Tres pedidos a la misma conexión: nunca hay dos llamadas a la vez.
    let b = banco(mundo_texto(None), Duration::from_millis(30));
    let tareas: Vec<_> = (0..3)
        .map(|_| {
            let e = Arc::clone(&b.ejecutor);
            tokio::spawn(async move { e.texto(empresa(), pedido(None)).await })
        })
        .collect();
    for t in tareas {
        t.await.unwrap().unwrap();
    }
    assert_eq!(b.proveedores.llamadas_a(1), 3);
    assert_eq!(b.proveedores.maximo_en_vuelo.load(Ordering::SeqCst), 1);

    // Dos marcas con conexiones distintas sí van a la par.
    let mundo = mundo_texto(None).ruta(
        TareaIa::Texto,
        Some(marca(7)),
        Orden::Principal,
        "m7",
        suscripcion(2),
    );
    let b = banco(mundo, Duration::from_millis(60));
    let (a, c) = (Arc::clone(&b.ejecutor), Arc::clone(&b.ejecutor));
    let t1 = tokio::spawn(async move { a.texto(empresa(), pedido(None)).await });
    let t2 = tokio::spawn(async move { c.texto(empresa(), pedido(Some(marca(7)))).await });
    t1.await.unwrap().unwrap();
    t2.await.unwrap().unwrap();
    assert_eq!(b.proveedores.maximo_en_vuelo.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn quien_espera_el_turno_no_llama_si_la_conexion_se_quedo_sin_cupo_mientras_tanto() {
    let b = banco(mundo_texto(None), Duration::from_millis(40));
    b.proveedores
        .guion(1, Err(ErrorProveedor::SinCupo { vuelve_en: None }));
    let (a, c) = (Arc::clone(&b.ejecutor), Arc::clone(&b.ejecutor));
    let primero = tokio::spawn(async move { a.texto(empresa(), pedido(None)).await });
    tokio::time::sleep(Duration::from_millis(10)).await;
    let segundo = tokio::spawn(async move { c.texto(empresa(), pedido(None)).await });
    let (e1, e2) = (
        primero.await.unwrap().unwrap_err(),
        segundo.await.unwrap().unwrap_err(),
    );
    assert!(matches!(e1, ErrorIa::SinCupo { .. }));
    assert!(matches!(e2, ErrorIa::SinCupo { .. }));
    // Una sola llamada al proveedor: el segundo vio la conexión sin cupo al tener su turno.
    assert_eq!(b.proveedores.llamadas_a(1), 1);
    assert_eq!(b.ejecuciones.abiertas.lock().unwrap().len(), 1);
}
