//! El simulador de la red (spec 023, R13, R15, R16, R17, R19, P9-A y P11-A), sin base ni red: idempotente por clave, cada fallo
//! provocado, los límites de cada red, el tope de borradores de TikTok, el tiempo máximo y las métricas deterministas.
#![allow(clippy::unwrap_used)]

use publicaciones_application::ports::outbound::{
    DestinoId, LaminaPublica, MedirEnRed, PublicarEnRed, ResultadoPublicacion, SolicitudPublicacion,
    VerificarEnRed,
};
use publicaciones_domain::{Plataforma, Ubicacion};
use publicaciones_outbound::{RedSimulada, fallas_desde_json};
use std::time::Duration;
use uuid::Uuid;

/// Arma una entrega con una imagen y una clave nueva para el simulador.
fn solicitud(red: Plataforma, cuenta: &str, texto: &str) -> SolicitudPublicacion {
    SolicitudPublicacion {
        clave_idempotencia: DestinoId::desde(Uuid::new_v4()),
        red,
        ubicacion: Ubicacion::Feed,
        cuenta_externa: cuenta.into(),
        titulo: "Cómo fijar tu precio".into(),
        texto: texto.into(),
        laminas: vec![LaminaPublica {
            orden: 1,
            archivo: Uuid::new_v4(),
        }],
    }
}

/// Activa los fallos del guion con un plazo breve para probar la espera.
fn red(fallas: &str) -> RedSimulada {
    RedSimulada::nueva(fallas_desde_json(fallas).unwrap(), Duration::from_millis(200))
}

// Aceptación: 023-R15
#[tokio::test]
async fn repetir_la_entrega_con_la_misma_clave_devuelve_lo_mismo() {
    let r = red("");
    let s = solicitud(Plataforma::Instagram, "cuenta", "Tu precio dice quién eres.");
    let primera = r.publicar(&s).await;
    assert!(
        matches!(&primera, ResultadoPublicacion::Publicada { id_externo, enlace, .. }
        if id_externo.starts_with("sim-instagram-") && enlace.starts_with("https://simulado.local/"))
    );
    assert_eq!(r.publicar(&s).await, primera);
    // Otro simulador (un reinicio) da el mismo id para la misma clave.
    assert_eq!(red("").publicar(&s).await, primera);
}

// Aceptación: 023-R16
#[tokio::test]
async fn cada_falla_provocada_ocurre_sus_veces_y_luego_sale() {
    let r = red(
        r#"{"c-rechaza": {"tipo": "rechazar", "veces": 2}, "c-limite": {"tipo": "limite", "espera_segundos": 60}}"#,
    );
    for _ in 0..2 {
        let s = solicitud(Plataforma::Instagram, "c-rechaza", "texto");
        assert!(matches!(
            r.publicar(&s).await,
            ResultadoPublicacion::Rechazada { .. }
        ));
    }
    let s = solicitud(Plataforma::Instagram, "c-rechaza", "texto");
    assert!(matches!(
        r.publicar(&s).await,
        ResultadoPublicacion::Publicada { .. }
    ));
    let s = solicitud(Plataforma::Facebook, "c-limite", "texto");
    assert!(matches!(
        r.publicar(&s).await,
        ResultadoPublicacion::LimiteDeRed { .. }
    ));
    assert!(matches!(
        r.publicar(&s).await,
        ResultadoPublicacion::Publicada { .. }
    ));
}

// Aceptación: 023-R16
#[tokio::test]
async fn lo_incierto_se_encuentra_al_verificar_solo_si_salio() {
    let r = red(r#"{"salio": {"tipo": "incierta", "salio": true}, "no-salio": {"tipo": "incierta"}}"#);
    let si = solicitud(Plataforma::Instagram, "salio", "Tu precio dice quién eres.");
    assert!(matches!(
        r.publicar(&si).await,
        ResultadoPublicacion::Incierta { .. }
    ));
    assert!(
        r.buscar_reciente(si.clave_idempotencia, Plataforma::Instagram, "salio", "Tu precio")
            .await
            .is_some()
    );
    let no = solicitud(Plataforma::Instagram, "no-salio", "Otro texto.");
    assert!(matches!(
        r.publicar(&no).await,
        ResultadoPublicacion::Incierta { .. }
    ));
    assert!(
        r.buscar_reciente(no.clave_idempotencia, Plataforma::Instagram, "no-salio", "Otro")
            .await
            .is_none()
    );
}

// Aceptación: 023-R16
#[tokio::test]
async fn una_red_lenta_pasa_el_tiempo_maximo_y_queda_incierta() {
    let r = red(r#"{"lenta": {"tipo": "lenta"}}"#);
    let s = solicitud(Plataforma::Instagram, "lenta", "Texto lento.");
    assert!(matches!(
        r.publicar(&s).await,
        ResultadoPublicacion::Incierta { .. }
    ));
}

// Aceptación: 023-R17
#[tokio::test]
async fn los_limites_de_la_red_rechazan_antes_de_publicar() {
    let r = red("");
    let largo = solicitud(Plataforma::Instagram, "c", &"a".repeat(2201));
    assert!(matches!(
        r.publicar(&largo).await,
        ResultadoPublicacion::Rechazada { .. }
    ));
    let mut sin_fotos = solicitud(Plataforma::Tiktok, "c", "texto");
    sin_fotos.laminas.clear();
    assert!(matches!(
        r.publicar(&sin_fotos).await,
        ResultadoPublicacion::Rechazada { .. }
    ));
}

// Aceptación: 023-R13 — TikTok en modo borrador: aviso de la bandeja y tope de 5 cada 24 h (P11-A).
#[tokio::test]
async fn tiktok_va_a_la_bandeja_y_admite_cinco_borradores_al_dia() {
    let r = red("");
    for _ in 0..5 {
        match r.publicar(&solicitud(Plataforma::Tiktok, "tt", "texto")).await {
            ResultadoPublicacion::Publicada { detalle, .. } => {
                assert!(detalle.unwrap().contains("bandeja de TikTok"))
            }
            otro => panic!("{otro:?}"),
        }
    }
    assert!(matches!(
        r.publicar(&solicitud(Plataforma::Tiktok, "tt", "texto")).await,
        ResultadoPublicacion::LimiteDeRed { .. }
    ));
}

// Aceptación: 023-R19
#[tokio::test]
async fn las_metricas_son_deterministas_y_solo_de_ids_del_simulador() {
    let r = red("");
    let dia = time::Date::from_calendar_date(2026, time::Month::December, 17).unwrap();
    let a = r
        .medir(Plataforma::Instagram, "c", "sim-instagram-1", dia)
        .await
        .unwrap();
    assert_eq!(
        r.medir(Plataforma::Instagram, "c", "sim-instagram-1", dia)
            .await
            .unwrap(),
        a
    );
    assert!(a.visualizaciones >= a.alcance);
    assert!(
        r.medir(Plataforma::Instagram, "c", "17841400000000000", dia)
            .await
            .is_none()
    );
}

#[test]
fn las_fallas_mal_escritas_no_se_aceptan() {
    assert!(fallas_desde_json(r#"{"c": {"tipo": "explotar"}}"#).is_err());
    assert!(fallas_desde_json("").unwrap().is_empty());
}

// Aceptación: 023-R16. Una historia no confirma otra entrega incierta de la misma pieza en el feed (#76).
#[tokio::test]
async fn regresion_feed_incierto_no_se_confirma_con_la_historia() {
    let r = red(r#"{"escuela":{"tipo":"incierta","salio":false}}"#);
    let feed = solicitud(Plataforma::Instagram, "escuela", "Tu precio dice quién eres.");
    let historia = SolicitudPublicacion {
        clave_idempotencia: DestinoId::desde(Uuid::new_v4()),
        ubicacion: Ubicacion::Historia,
        ..feed.clone()
    };
    assert!(matches!(
        r.publicar(&feed).await,
        ResultadoPublicacion::Incierta { .. }
    ));
    let ResultadoPublicacion::Publicada { id_externo, .. } = r.publicar(&historia).await else {
        panic!("la historia debe salir");
    };
    let hallazgo = r
        .buscar_reciente(
            feed.clave_idempotencia,
            feed.red,
            &feed.cuenta_externa,
            "Tu precio",
        )
        .await;
    assert!(
        hallazgo.is_none(),
        "la historia no confirma el feed: {hallazgo:?}"
    );
    let ResultadoPublicacion::Publicada { id_externo: otro, .. } = r.publicar(&feed).await else {
        panic!("el feed debe poder reintentarse");
    };
    assert_ne!(otro, id_externo);
    let hallazgo = r
        .buscar_reciente(
            feed.clave_idempotencia,
            feed.red,
            &feed.cuenta_externa,
            "Tu precio",
        )
        .await
        .unwrap();
    assert_eq!(hallazgo.id_externo, otro);
    let hallazgo = r
        .buscar_reciente(
            historia.clave_idempotencia,
            historia.red,
            &historia.cuenta_externa,
            "Tu precio",
        )
        .await
        .unwrap();
    assert_eq!(hallazgo.id_externo, id_externo);
}
