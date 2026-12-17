//! El aviso de invitación a una empresa (spec 013, pieza B): redacción del correo con el enlace de un solo uso e idempotencia por
//! número de envío. No usa base ni red.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::ColaEnMemoria;
use kernel::EmpresaId;
use notificaciones_api::{Aviso, Encolado, EncolarAviso, ErrorEncolar};
use notificaciones_application::ServicioComandosNotificaciones;
use time::OffsetDateTime;
use uuid::Uuid;

/// 2026-12-23 15:05 UTC: en Lima son las 10:05 del mismo día.
fn vence() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_798_038_300).unwrap()
}

fn invitacion(envio: u32, enlace: &str) -> Aviso {
    Aviso::InvitacionAEmpresa {
        empresa: EmpresaId::desde(Uuid::from_u128(100)),
        empresa_nombre: "Escuela Renaser".into(),
        invitacion: Uuid::from_u128(7).to_string(),
        envio,
        correo: "Rosa@Renaser.pe".into(),
        nombre: "Rosa Quispe".into(),
        rol: "Marketing".into(),
        enlace: enlace.into(),
        vence_en: vence(),
    }
}

const ENLACE: &str = "http://localhost:3000/aceptar-invitacion#token=abc123";

// Aceptación: 013-R5
#[tokio::test]
async fn la_invitacion_sale_por_correo_con_el_enlace_el_rol_y_la_fecha_de_vencimiento() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    assert_eq!(s.encolar(invitacion(1, ENLACE)).await.unwrap(), Encolado::Nuevo);
    let f = cola.una();
    assert_eq!(f.contenido.correo().como_texto(), "rosa@renaser.pe");
    assert_eq!(
        f.contenido.asunto().como_texto(),
        "Te invitaron a Escuela Renaser en el CRM de Renaser"
    );
    let cuerpo = f.contenido.cuerpo().como_texto();
    assert!(cuerpo.contains("Hola Rosa Quispe"), "{cuerpo}");
    assert!(cuerpo.contains("con el rol Marketing"), "{cuerpo}");
    assert!(cuerpo.contains(ENLACE), "{cuerpo}");
    assert!(
        cuerpo.contains("23/12/2026 a las 10:05 (hora de Lima)"),
        "{cuerpo}"
    );
    // Español de Perú con tuteo: nada de «usted».
    assert!(!cuerpo.to_lowercase().contains("usted"), "{cuerpo}");
}

#[tokio::test]
async fn el_mismo_envio_no_se_duplica_pero_un_reenvio_si_sale() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    assert_eq!(s.encolar(invitacion(1, ENLACE)).await.unwrap(), Encolado::Nuevo);
    assert_eq!(
        s.encolar(invitacion(1, ENLACE)).await.unwrap(),
        Encolado::YaEstaba
    );
    assert_eq!(
        s.encolar(invitacion(2, "http://localhost:3000/x?token=otro"))
            .await
            .unwrap(),
        Encolado::Nuevo
    );
    assert_eq!(cola.filas().len(), 2);
}

// Seguridad: un nombre con saltos de línea no inyecta cabeceras en el asunto, y un enlace no puede traer espacios ni controles.
#[tokio::test]
async fn los_controles_no_llegan_al_asunto_ni_al_enlace() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    let Aviso::InvitacionAEmpresa {
        empresa,
        invitacion,
        envio,
        correo,
        rol,
        vence_en,
        ..
    } = invitacion(1, ENLACE)
    else {
        unreachable!()
    };
    s.encolar(Aviso::InvitacionAEmpresa {
        empresa,
        empresa_nombre: "Renaser\r\nBcc: otro@x.pe".into(),
        invitacion,
        envio,
        correo,
        nombre: "Rosa\nQuispe".into(),
        rol,
        enlace: "http://x.pe/a?token=1\r\nBcc: z@x.pe".into(),
        vence_en,
    })
    .await
    .unwrap();
    let f = cola.una();
    assert_eq!(
        f.contenido.asunto().como_texto(),
        "Te invitaron a Renaser Bcc: otro@x.pe en el CRM de Renaser"
    );
    assert!(
        f.contenido
            .cuerpo()
            .como_texto()
            .contains("http://x.pe/a?token=1Bcc:z@x.pe")
    );
}

#[tokio::test]
async fn un_correo_invalido_no_se_encola() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    let Aviso::InvitacionAEmpresa {
        empresa,
        empresa_nombre,
        invitacion,
        envio,
        nombre,
        rol,
        enlace,
        vence_en,
        ..
    } = invitacion(1, ENLACE)
    else {
        unreachable!()
    };
    let e = s
        .encolar(Aviso::InvitacionAEmpresa {
            empresa,
            empresa_nombre,
            invitacion,
            envio,
            correo: "no-es-correo".into(),
            nombre,
            rol,
            enlace,
            vence_en,
        })
        .await
        .unwrap_err();
    assert!(matches!(e, ErrorEncolar::Invalido(_)), "{e:?}");
    assert!(cola.filas().is_empty());
}
