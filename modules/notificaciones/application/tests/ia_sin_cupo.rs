//! Aviso de IA sin cupo (spec 014): redacción en hora de Lima, idempotencia por corte y limpieza de nombres. Con dobles
//! de los puertos, sin base ni red.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::ColaEnMemoria;
use kernel::{EmpresaId, UsuarioId};
use notificaciones_api::{Aviso, Encolado, EncolarAviso, ErrorEncolar, MotivoIaSinCupo};
use notificaciones_application::ServicioComandosNotificaciones;
use time::OffsetDateTime;
use uuid::Uuid;

/// 2026-12-15 21:25 UTC, que en Lima son las 16:25.
const DESDE: i64 = 1_797_369_900;
/// 2026-12-16 05:00 UTC, que en Lima son las 00:00 del 16.
const VUELVE: i64 = 1_797_397_200;

fn momento(segundos: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(segundos).unwrap()
}

fn aviso(usuario: u128, motivo: MotivoIaSinCupo, desde: i64, vuelve_en: Option<i64>) -> Aviso {
    Aviso::IaSinCupo {
        empresa: EmpresaId::desde(Uuid::from_u128(100)),
        empresa_nombre: "Escuela Renaser".into(),
        usuario: UsuarioId::desde(Uuid::from_u128(usuario)),
        correo: "Lucia@Renaser.pe".into(),
        nombre: "Lucía Ramos".into(),
        motivo,
        desde: momento(desde),
        vuelve_en: vuelve_en.map(momento),
    }
}

// Aceptación: 014-A1
#[tokio::test]
async fn sin_cupo_con_vuelta_queda_pendiente_con_la_hora_de_lima() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    let a = aviso(1, MotivoIaSinCupo::SinCupo, DESDE, Some(VUELVE));
    assert_eq!(s.encolar(a).await.unwrap(), Encolado::Nuevo);
    let f = cola.una();
    assert_eq!(f.contenido.correo().como_texto(), "lucia@renaser.pe");
    assert_eq!(
        f.contenido.asunto().como_texto(),
        "La IA de Escuela Renaser se quedó sin cupo"
    );
    let cuerpo = f.contenido.cuerpo().como_texto();
    assert!(cuerpo.contains("Hola Lucía Ramos"), "{cuerpo}");
    assert!(
        cuerpo.contains("15/12/2026 a las 16:25 (hora de Lima)"),
        "{cuerpo}"
    );
    assert!(
        cuerpo.contains("disponible el 16/12/2026 a las 00:00 (hora de Lima)"),
        "{cuerpo}"
    );
    assert!(cuerpo.contains("renueven"), "{cuerpo}");
}

// Aceptación: 014-A2
#[tokio::test]
async fn el_mismo_corte_dos_veces_deja_un_envio_y_otro_corte_otro() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    let corte = || aviso(1, MotivoIaSinCupo::SinCupo, DESDE, None);
    assert_eq!(s.encolar(corte()).await.unwrap(), Encolado::Nuevo);
    assert_eq!(s.encolar(corte()).await.unwrap(), Encolado::YaEstaba);
    assert_eq!(cola.filas().len(), 1);
    let otro_corte = aviso(1, MotivoIaSinCupo::SinCupo, DESDE + 3600, None);
    assert_eq!(s.encolar(otro_corte).await.unwrap(), Encolado::Nuevo);
    let otra_persona = aviso(2, MotivoIaSinCupo::SinCupo, DESDE, None);
    assert_eq!(s.encolar(otra_persona).await.unwrap(), Encolado::Nuevo);
    assert_eq!(cola.filas().len(), 3);
}

// Aceptación: 014-A3
#[tokio::test]
async fn sesion_vencida_sin_vuelta_pide_reconectar_y_no_da_hora_de_vuelta() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    s.encolar(aviso(1, MotivoIaSinCupo::SesionVencida, DESDE, None))
        .await
        .unwrap();
    let f = cola.una();
    assert_eq!(
        f.contenido.asunto().como_texto(),
        "La sesión de ChatGPT de Escuela Renaser venció"
    );
    let cuerpo = f.contenido.cuerpo().como_texto();
    assert!(cuerpo.contains("vuelvan a conectar"), "{cuerpo}");
    assert!(!cuerpo.contains("disponible el"), "{cuerpo}");
}

#[tokio::test]
async fn un_correo_invalido_no_se_encola_y_los_nombres_se_limpian() {
    let cola = ColaEnMemoria::default();
    let s = ServicioComandosNotificaciones::nuevo(cola.clone());
    let Aviso::IaSinCupo {
        empresa,
        usuario,
        motivo,
        desde,
        vuelve_en,
        ..
    } = aviso(1, MotivoIaSinCupo::SinCupo, DESDE, None)
    else {
        unreachable!()
    };
    let malo = Aviso::IaSinCupo {
        empresa,
        empresa_nombre: "Renaser".into(),
        usuario,
        correo: "lucia@renaser.pe\r\nBcc: otro@x.pe".into(),
        nombre: "Lucía".into(),
        motivo,
        desde,
        vuelve_en,
    };
    let e = s.encolar(malo).await.unwrap_err();
    assert!(
        matches!(&e, ErrorEncolar::Invalido(m) if m.starts_with("correo")),
        "{e:?}"
    );
    assert!(cola.filas().is_empty());
    let sucio = Aviso::IaSinCupo {
        empresa,
        empresa_nombre: "Renaser\r\nBcc: otro@x.pe".into(),
        usuario,
        correo: "lucia@renaser.pe".into(),
        nombre: "Lucía\nRamos".into(),
        motivo,
        desde,
        vuelve_en,
    };
    s.encolar(sucio).await.unwrap();
    let f = cola.una();
    assert_eq!(
        f.contenido.asunto().como_texto(),
        "La IA de Renaser Bcc: otro@x.pe se quedó sin cupo"
    );
    assert_eq!(f.contenido.nombre().como_texto(), "Lucía Ramos");
}
