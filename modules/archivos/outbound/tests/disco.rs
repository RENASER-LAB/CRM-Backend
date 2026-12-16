//! El almacén en disco local contra una carpeta temporal de la prueba (dentro de `target`): guarda y lee, no duplica, no
//! deja temporales, escribe solo dentro de su directorio y falla con claridad cuando el disco no deja. No necesita base.
#![allow(clippy::unwrap_used)]

use archivos_application::ports::outbound::{GuardarBytes, LeerBytes};
use archivos_domain::Huella;
use archivos_outbound::AlmacenEnDisco;
use kernel::{EmpresaId, ErrorAlmacen};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Una carpeta nueva para una prueba, que se borra al terminar (también si la prueba falla).
struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva() -> Self {
        Self(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("archivos-disco-{}", Uuid::new_v4())))
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn empresa(n: u128) -> EmpresaId {
    EmpresaId::desde(Uuid::from_u128(n))
}

fn huella(c: char) -> Huella {
    Huella::desde_texto(&c.to_string().repeat(64)).unwrap()
}

/// Los nombres de lo que hay dentro de una carpeta, en orden.
fn nombres(carpeta: &Path) -> Vec<String> {
    let mut n: Vec<String> = std::fs::read_dir(carpeta)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    n.sort();
    n
}

#[tokio::test]
async fn guarda_en_la_carpeta_de_la_empresa_con_la_huella_como_nombre_y_lo_lee() {
    let c = Carpeta::nueva();
    let almacen = AlmacenEnDisco::nuevo(&c.0);
    let h = huella('a');
    let ruta = almacen.guardar(empresa(1), &h, b"contenido").await.unwrap();
    assert_eq!(ruta, format!("{}/{}", empresa(1), h.como_texto()));
    let en_disco = c.0.join(empresa(1).to_string()).join(h.como_texto());
    assert_eq!(std::fs::read(&en_disco).unwrap(), b"contenido");
    assert_eq!(
        almacen.leer(empresa(1), &h).await.unwrap(),
        Some(b"contenido".to_vec())
    );
}

#[tokio::test]
async fn guardar_lo_mismo_dos_veces_deja_un_solo_archivo_y_ningun_temporal() {
    let c = Carpeta::nueva();
    let almacen = AlmacenEnDisco::nuevo(&c.0);
    let h = huella('b');
    let primera = almacen.guardar(empresa(1), &h, b"igual").await.unwrap();
    let segunda = almacen.guardar(empresa(1), &h, b"igual").await.unwrap();
    assert_eq!(primera, segunda);
    assert_eq!(
        nombres(&c.0.join(empresa(1).to_string())),
        vec![h.como_texto().to_owned()]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn muchas_escrituras_a_la_vez_del_mismo_contenido_dejan_un_solo_archivo_entero() {
    let c = Carpeta::nueva();
    let almacen = std::sync::Arc::new(AlmacenEnDisco::nuevo(&c.0));
    let h = huella('c');
    let bytes = vec![9u8; 100_000];
    let tareas: Vec<_> = (0..8)
        .map(|_| {
            let (a, h, b) = (almacen.clone(), h.clone(), bytes.clone());
            tokio::spawn(async move { a.guardar(empresa(1), &h, &b).await })
        })
        .collect();
    for t in tareas {
        t.await.unwrap().unwrap();
    }
    assert_eq!(
        nombres(&c.0.join(empresa(1).to_string())),
        vec![h.como_texto().to_owned()]
    );
    assert_eq!(almacen.leer(empresa(1), &h).await.unwrap(), Some(bytes));
}

#[tokio::test]
async fn cada_empresa_tiene_su_carpeta_y_no_ve_los_bytes_de_otra() {
    let c = Carpeta::nueva();
    let almacen = AlmacenEnDisco::nuevo(&c.0);
    let h = huella('d');
    almacen.guardar(empresa(1), &h, b"de la uno").await.unwrap();
    assert_eq!(almacen.leer(empresa(2), &h).await.unwrap(), None);
    almacen.guardar(empresa(2), &h, b"de la dos").await.unwrap();
    assert_eq!(
        almacen.leer(empresa(1), &h).await.unwrap(),
        Some(b"de la uno".to_vec())
    );
    assert_eq!(
        almacen.leer(empresa(2), &h).await.unwrap(),
        Some(b"de la dos".to_vec())
    );
}

#[tokio::test]
async fn leer_lo_que_no_existe_da_nada() {
    let c = Carpeta::nueva();
    let almacen = AlmacenEnDisco::nuevo(&c.0);
    assert_eq!(almacen.leer(empresa(1), &huella('e')).await.unwrap(), None);
}

#[tokio::test]
async fn solo_se_escribe_dentro_del_directorio_y_la_huella_no_puede_salirse() {
    let c = Carpeta::nueva();
    let almacen = AlmacenEnDisco::nuevo(&c.0);
    almacen.guardar(empresa(1), &huella('f'), b"x").await.unwrap();
    // Todo lo creado está bajo el directorio: una sola carpeta, la de la empresa.
    assert_eq!(nombres(&c.0), vec![empresa(1).to_string()]);
    // Una huella con forma de ruta ni siquiera existe como valor: el almacén no tiene cómo recibirla.
    for hostil in ["../../etc/passwd", "/etc/passwd", "a/../b", "..", ""] {
        assert!(Huella::desde_texto(hostil).is_err(), "{hostil}");
    }
}

#[tokio::test]
async fn si_el_disco_no_deja_escribir_falla_con_error_interno_y_no_deja_basura() {
    let c = Carpeta::nueva();
    std::fs::create_dir_all(&c.0).unwrap();
    // El «directorio» del almacén es en realidad un archivo: no se puede crear nada dentro.
    let archivo = c.0.join("no-es-carpeta");
    std::fs::write(&archivo, b"x").unwrap();
    let almacen = AlmacenEnDisco::nuevo(&archivo);
    let e = almacen.guardar(empresa(1), &huella('a'), b"x").await.unwrap_err();
    assert!(matches!(e, ErrorAlmacen::Interno(_)), "{e:?}");
    assert_eq!(nombres(&c.0), vec!["no-es-carpeta".to_owned()]);
}

#[tokio::test]
async fn un_fallo_al_renombrar_borra_el_temporal() {
    let c = Carpeta::nueva();
    let almacen = AlmacenEnDisco::nuevo(&c.0);
    let h = huella('9');
    // El destino es una carpeta no vacía de otro tamaño: el renombrado falla después de haber escrito el temporal.
    let destino = c.0.join(empresa(1).to_string()).join(h.como_texto());
    std::fs::create_dir_all(destino.join("dentro")).unwrap();
    let e = almacen.guardar(empresa(1), &h, b"x").await.unwrap_err();
    assert!(matches!(e, ErrorAlmacen::Interno(_)), "{e:?}");
    assert_eq!(
        nombres(&c.0.join(empresa(1).to_string())),
        vec![h.como_texto().to_owned()]
    );
}
