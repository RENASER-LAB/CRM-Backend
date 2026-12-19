//! Casos de uso de archivos con dobles de los puertos: guardar sin duplicar, validar tipo y tamaño, leer solo lo de la
//! empresa y fallar sin dejar un registro sin bytes (spec 012, T2). No usan base ni disco.
#![allow(clippy::unwrap_used)]

mod comun;

use archivos_api::{ArchivoId, ContenidoArchivo, ErrorGuardarArchivo, GuardarArchivo, LeerArchivo};
use archivos_application::{ServicioComandosArchivos, ServicioConsultasArchivos};
use comun::{AlmacenEnMemoria, HuellaDeMentira, RegistroEnMemoria};
use kernel::{EmpresaId, ErrorAlmacen};
use std::num::NonZeroU64;
use uuid::Uuid;

const TOPE: u64 = 100;
const PNG: &str = "image/png";

fn empresa(n: u128) -> EmpresaId {
    EmpresaId::desde(Uuid::from_u128(n))
}

/// Todo el cableado de una prueba: los dobles, y los dos servicios armados sobre ellos con el mismo tope.
struct Mundo {
    huellas: HuellaDeMentira,
    registro: RegistroEnMemoria,
    almacen: AlmacenEnMemoria,
    comandos: ServicioComandosArchivos<HuellaDeMentira, RegistroEnMemoria, AlmacenEnMemoria>,
    consultas: ServicioConsultasArchivos<RegistroEnMemoria, AlmacenEnMemoria>,
}

/// El mundo de una prueba con el tope dado y todas las personas existentes.
fn mundo_con_tope(tope: u64) -> Mundo {
    mundo_con(RegistroEnMemoria::con_empresas(&[empresa(1), empresa(2)]), tope)
}

/// El mundo de una prueba sobre ese registro y con ese tope.
fn mundo_con(registro: RegistroEnMemoria, tope: u64) -> Mundo {
    let huellas = HuellaDeMentira::default();
    let almacen = AlmacenEnMemoria::default();
    Mundo {
        comandos: ServicioComandosArchivos::nuevo(
            huellas.clone(),
            registro.clone(),
            almacen.clone(),
            NonZeroU64::new(tope).unwrap(),
        ),
        consultas: ServicioConsultasArchivos::nuevo(registro.clone(), almacen.clone()),
        huellas,
        registro,
        almacen,
    }
}

fn mundo() -> Mundo {
    mundo_con_tope(TOPE)
}

#[tokio::test]
async fn guardar_y_leer_devuelve_los_mismos_bytes_y_el_tipo() {
    let m = mundo();
    let quien = Some(Uuid::from_u128(77));
    let id = m
        .comandos
        .guardar(empresa(1), b"contenido".to_vec(), PNG, quien)
        .await
        .unwrap();
    let leido = m.consultas.leer(empresa(1), id).await.unwrap();
    assert_eq!(
        leido,
        Some(ContenidoArchivo {
            bytes: b"contenido".to_vec(),
            tipo_mime: PNG.into()
        })
    );
    let guardado = m.registro.archivos();
    assert_eq!(guardado.len(), 1);
    assert_eq!(guardado[0].subido_por(), quien);
    assert_eq!(guardado[0].bytes(), 9);
}

/// El almacenamiento de páginas admite el mismo tipo HTML que el dominio y la migración 0003.
#[tokio::test]
async fn los_tipos_permitidos_incluida_la_pagina_de_landing_se_guardan() {
    let m = mundo();
    let tipos = ["image/png", "image/jpeg", "image/webp", "video/mp4", "text/html"];
    for (n, tipo) in tipos.into_iter().enumerate() {
        m.comandos
            .guardar(empresa(1), vec![n as u8 + 1], tipo, None)
            .await
            .unwrap();
    }
    assert_eq!(m.registro.archivos().len(), tipos.len());
}

#[tokio::test]
async fn el_mismo_contenido_en_la_misma_empresa_no_se_duplica() {
    let m = mundo();
    let a = m
        .comandos
        .guardar_con_detalle(empresa(1), b"igual", PNG, None)
        .await
        .unwrap();
    let b = m
        .comandos
        .guardar_con_detalle(empresa(1), b"igual", PNG, None)
        .await
        .unwrap();
    assert_eq!((a.id, a.nuevo, b.id, b.nuevo), (a.id, true, a.id, false));
    assert_eq!(m.registro.archivos().len(), 1, "un solo registro");
    assert_eq!(m.almacen.cuantos(), 1, "un solo contenido");
}

#[tokio::test]
async fn el_mismo_contenido_en_otra_empresa_es_otro_archivo() {
    let m = mundo();
    let a = m
        .comandos
        .guardar(empresa(1), b"igual".to_vec(), PNG, None)
        .await
        .unwrap();
    let b = m
        .comandos
        .guardar(empresa(2), b"igual".to_vec(), PNG, None)
        .await
        .unwrap();
    assert_ne!(a, b);
    assert_eq!((m.registro.archivos().len(), m.almacen.cuantos()), (2, 2));
}

#[tokio::test]
async fn un_tipo_no_permitido_se_rechaza_sin_guardar_nada() {
    let m = mundo();
    for tipo in [
        "image/gif",
        "application/pdf",
        "text/html; charset=utf-8",
        "image/svg+xml",
        "",
    ] {
        let e = m
            .comandos
            .guardar(empresa(1), b"x".to_vec(), tipo, None)
            .await
            .unwrap_err();
        assert!(matches!(e, ErrorGuardarArchivo::Invalido(_)), "{tipo}: {e:?}");
    }
    assert_eq!((m.registro.archivos().len(), m.almacen.escrituras()), (0, 0));
}

#[tokio::test]
async fn un_archivo_vacio_se_rechaza_sin_guardar_nada() {
    let m = mundo();
    let e = m
        .comandos
        .guardar(empresa(1), Vec::new(), PNG, None)
        .await
        .unwrap_err();
    assert!(matches!(e, ErrorGuardarArchivo::Invalido(_)));
    assert_eq!((m.registro.archivos().len(), m.almacen.escrituras()), (0, 0));
}

#[tokio::test]
async fn un_archivo_mas_grande_que_el_tope_se_rechaza_y_justo_en_el_tope_pasa() {
    let m = mundo();
    let e = m
        .comandos
        .guardar(empresa(1), vec![1; 101], PNG, None)
        .await
        .unwrap_err();
    assert!(matches!(e, ErrorGuardarArchivo::Invalido(_)));
    assert_eq!((m.registro.archivos().len(), m.almacen.escrituras()), (0, 0));
    assert!(
        m.comandos
            .guardar(empresa(1), vec![1; 100], PNG, None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn el_tope_lo_decide_quien_arma_el_servicio() {
    let chico = mundo_con_tope(10);
    let grande = mundo_con_tope(1_000);
    let bytes = vec![7u8; 50];
    assert!(
        chico
            .comandos
            .guardar(empresa(1), bytes.clone(), PNG, None)
            .await
            .is_err()
    );
    assert!(
        grande
            .comandos
            .guardar(empresa(1), bytes, PNG, None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn una_empresa_que_no_existe_se_dice_y_no_deja_registro() {
    let m = mundo();
    let e = m
        .comandos
        .guardar(empresa(9), b"x".to_vec(), PNG, None)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorGuardarArchivo::EmpresaNoExiste);
    assert!(m.registro.archivos().is_empty());
    assert_eq!(
        m.almacen.cuantos(),
        0,
        "los bytes que dejó el intento se quitaron"
    );
}

/// Issue #46: `subido_por` que no es una persona es un error tipado, no un fallo interno; no queda registro y los bytes que
/// dejó el intento se quitan.
#[tokio::test]
async fn una_persona_que_no_existe_se_dice_sin_registro_ni_bytes() {
    let real = Uuid::from_u128(7);
    let m = mundo_con(
        RegistroEnMemoria::con_empresas(&[empresa(1)]).con_personas(&[real]),
        TOPE,
    );
    let e = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, Some(Uuid::from_u128(8)))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorGuardarArchivo::PersonaNoExiste);
    assert_eq!((m.registro.archivos().len(), m.almacen.cuantos()), (0, 0));
    // Con una persona real, o ninguna, se guarda.
    assert!(
        m.comandos
            .guardar(empresa(1), b"x".to_vec(), PNG, Some(real))
            .await
            .is_ok()
    );
    assert!(
        m.comandos
            .guardar(empresa(1), b"y".to_vec(), PNG, None)
            .await
            .is_ok()
    );
}

/// Los bytes que un registro ya usa no se quitan: el mismo contenido, guardado antes por una persona real, sigue completo
/// aunque un segundo guardado con una persona inexistente falle.
#[tokio::test]
async fn los_bytes_que_otro_registro_usa_no_se_quitan_al_fallar_otro_guardado() {
    let real = Uuid::from_u128(7);
    let m = mundo_con(
        RegistroEnMemoria::con_empresas(&[empresa(1)]).con_personas(&[real]),
        TOPE,
    );
    let id = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, Some(real))
        .await
        .unwrap();
    let r = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, Some(Uuid::from_u128(8)))
        .await;
    // El mismo contenido ya está registrado: la clave de la persona no se vuelve a comprobar y devuelve el mismo archivo.
    assert_eq!(r.unwrap(), id);
    assert_eq!((m.registro.archivos().len(), m.almacen.cuantos()), (1, 1));
}

/// Una base caída no quita los bytes: el reintento los reutiliza (ya lo cubre `si_el_registro_falla_el_reintento…`), y
/// tampoco hace falta quitarlos si no se pudo saber si alguien los usa.
#[tokio::test]
async fn si_no_se_puede_saber_si_alguien_usa_los_bytes_no_se_quitan() {
    let real = Uuid::from_u128(7);
    let m = mundo_con(
        RegistroEnMemoria::con_empresas(&[empresa(1)]).con_personas(&[real]),
        TOPE,
    );
    m.registro.caer();
    let e = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, Some(Uuid::from_u128(8)))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorGuardarArchivo::Almacen(ErrorAlmacen::NoDisponible));
    assert_eq!(m.almacen.cuantos(), 1);
}

#[tokio::test]
async fn si_el_almacen_de_bytes_falla_no_queda_registro_sin_bytes() {
    let m = mundo();
    m.almacen.caer();
    let e = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, None)
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorGuardarArchivo::Almacen(ErrorAlmacen::Interno(_))),
        "{e:?}"
    );
    assert!(m.registro.archivos().is_empty(), "sin bytes no hay registro");
}

#[tokio::test]
async fn si_el_registro_falla_el_reintento_reutiliza_los_bytes_y_completa() {
    let m = mundo();
    m.registro.caer();
    let e = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, None)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorGuardarArchivo::Almacen(ErrorAlmacen::NoDisponible));
    assert_eq!((m.registro.archivos().len(), m.almacen.cuantos()), (0, 1));
    m.registro.levantar();
    let r = m
        .comandos
        .guardar_con_detalle(empresa(1), b"x", PNG, None)
        .await
        .unwrap();
    assert!(r.nuevo);
    assert_eq!((m.registro.archivos().len(), m.almacen.cuantos()), (1, 1));
}

#[tokio::test]
async fn si_la_huella_falla_no_se_guarda_nada() {
    let m = mundo();
    m.huellas.caer();
    let e = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, None)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorGuardarArchivo::Almacen(ErrorAlmacen::NoDisponible));
    assert_eq!((m.registro.archivos().len(), m.almacen.escrituras()), (0, 0));
}

#[tokio::test]
async fn leer_un_archivo_de_otra_empresa_o_inexistente_da_nada() {
    let m = mundo();
    let id = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, None)
        .await
        .unwrap();
    assert_eq!(
        m.consultas.leer(empresa(2), id).await.unwrap(),
        None,
        "de otra empresa"
    );
    let otro = ArchivoId::desde(Uuid::from_u128(5));
    assert_eq!(
        m.consultas.leer(empresa(1), otro).await.unwrap(),
        None,
        "inexistente"
    );
}

#[tokio::test]
async fn un_registro_sin_sus_bytes_es_un_error_interno_no_un_vacio() {
    let m = mundo();
    let id = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, None)
        .await
        .unwrap();
    m.almacen.vaciar();
    let e = m.consultas.leer(empresa(1), id).await.unwrap_err();
    assert!(matches!(e, ErrorAlmacen::Interno(_)), "{e:?}");
}

#[tokio::test]
async fn si_el_registro_de_lectura_falla_se_propaga_como_no_disponible() {
    let m = mundo();
    let id = m
        .comandos
        .guardar(empresa(1), b"x".to_vec(), PNG, None)
        .await
        .unwrap();
    m.registro.caer();
    assert_eq!(
        m.consultas.leer(empresa(1), id).await.unwrap_err(),
        ErrorAlmacen::NoDisponible
    );
}

/// La lectura usada por la transición de cuestionarios conserva la misma frontera de empresa.
#[tokio::test]
async fn leer_con_huella_solo_devuelve_el_registro_de_la_empresa() {
    // Seguridad: conocer el id de otra empresa no revela ni la huella ni los bytes.
    let m = mundo();
    let id = m
        .comandos
        .guardar(empresa(1), b"kit".to_vec(), PNG, None)
        .await
        .unwrap();
    assert!(
        m.consultas
            .leer_con_huella(empresa(2), id)
            .await
            .unwrap()
            .is_none()
    );
    let (contenido, huella) = m
        .consultas
        .leer_con_huella(empresa(1), id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(contenido.bytes, b"kit");
    assert_eq!(huella, m.registro.archivos()[0].huella().como_texto());
}
