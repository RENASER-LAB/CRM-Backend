//! El puerto de entrada de pedir (`PedirPublicaciones`): el formato y la red llegan como texto, se validan y, sin red,
//! se usa Instagram. El resto de las reglas del pedido están en `pedir.rs`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod doble;

use doble::*;
use publicaciones_application::ports::inbound::{DatosPedido, PedirPublicaciones};
use publicaciones_application::use_cases::{EntradaTrabajo, ErrorPedido, PedirPublicacion};

type Caso = PedirPublicacion<MarcasDoble, MarcasDoble, ColaMem, AuditoriaDoble, EntornoDoble, VisiblesDoble>;

fn caso(cola: &ColaMem) -> Caso {
    let marcas = MarcasDoble::default();
    PedirPublicacion::nuevo(
        marcas.clone(),
        marcas,
        cola.clone(),
        AuditoriaDoble::default(),
        EntornoDoble::nuevo(1),
        VisiblesDoble::default(),
    )
}

fn datos(formato: &str, plataforma: Option<&str>) -> DatosPedido {
    DatosPedido {
        marca: MARCA,
        formato: formato.into(),
        plataforma: plataforma.map(str::to_owned),
        tema: "Cómo fijar tu precio".into(),
        brief: None,
        laminas: None,
        evento: None,
        id_pedido: "pedido-1".into(),
    }
}

#[tokio::test]
async fn sin_red_el_pedido_va_a_instagram_y_con_red_va_a_esa() {
    for (red, esperada) in [
        (None, "instagram"),
        (Some("tiktok"), "tiktok"),
        (Some("facebook"), "facebook"),
    ] {
        let cola = ColaMem::default();
        caso(&cola)
            .pedir_publicacion(&actor("Marketing", EMPRESA), EMPRESA, datos("imagen", red))
            .await
            .unwrap();
        let entrada: EntradaTrabajo = serde_json::from_str(&cola.encolados()[0].entrada).unwrap();
        assert_eq!(
            (entrada.formato.as_str(), entrada.plataforma.as_str()),
            ("imagen", esperada)
        );
    }
}

#[tokio::test]
async fn un_formato_o_una_red_desconocidos_se_rechazan_y_no_se_encola_nada() {
    for (formato, red, campo) in [
        ("reel", None, "formato"),
        ("", None, "formato"),
        ("imagen", Some("myspace"), "plataforma"),
    ] {
        let cola = ColaMem::default();
        let e = caso(&cola)
            .pedir_publicacion(&actor("Marketing", EMPRESA), EMPRESA, datos(formato, red))
            .await
            .unwrap_err();
        assert!(
            matches!(&e, ErrorPedido::Invalido { campo: c, .. } if *c == campo),
            "{e:?}"
        );
        assert!(cola.encolados().is_empty());
    }
}

#[tokio::test]
async fn el_permiso_se_sigue_comprobando_por_el_puerto() {
    let cola = ColaMem::default();
    let e = caso(&cola)
        .pedir_publicacion(
            &actor("Atención al cliente", EMPRESA),
            EMPRESA,
            datos("imagen", None),
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorPedido::SinPermiso);
    assert!(cola.encolados().is_empty());
}
