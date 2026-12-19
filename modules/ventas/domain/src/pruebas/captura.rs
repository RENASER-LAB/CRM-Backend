//! La captura de un pago: el tipo sale de los bytes, tiene que coincidir con el declarado y no pasa del tope.

use crate::{Captura, ErrorVentas, MAX_BYTES_CAPTURA, TipoCaptura};

const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];
const JPEG: [u8; 6] = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0];
const WEBP: [u8; 12] = *b"RIFF\x10\0\0\0WEBP";

fn malo(motivo: &'static str) -> Result<Captura, ErrorVentas> {
    Err(ErrorVentas::dato("captura", motivo))
}

#[test]
fn una_imagen_valida_se_acepta_con_su_tipo_real() {
    assert_eq!(
        Captura::nueva("image/png", PNG.to_vec()).unwrap().tipo(),
        TipoCaptura::Png
    );
    assert_eq!(
        Captura::nueva("image/jpeg", JPEG.to_vec()).unwrap().tipo(),
        TipoCaptura::Jpeg
    );
    let webp = Captura::nueva("IMAGE/WEBP; charset=binary", WEBP.to_vec()).unwrap();
    assert_eq!(
        (webp.tipo().como_mime(), webp.bytes().len()),
        ("image/webp", 12),
        "sin importar mayúsculas ni parámetros"
    );
}

#[test]
fn el_tipo_declarado_tiene_que_coincidir_con_los_bytes() {
    assert_eq!(
        Captura::nueva("image/png", JPEG.to_vec()),
        malo("el archivo no es del tipo que dice ser")
    );
    assert_eq!(
        Captura::nueva("image/jpeg", WEBP.to_vec()),
        malo("el archivo no es del tipo que dice ser")
    );
    let texto = b"<script>alert(1)</script>".to_vec();
    assert_eq!(
        Captura::nueva("image/png", texto),
        malo("el archivo no es del tipo que dice ser"),
        "ni un texto disfrazado"
    );
    let casi_png = vec![0x89, b'P', b'N', b'G'];
    assert!(
        Captura::nueva("image/png", casi_png).is_err(),
        "la firma completa de PNG"
    );
}

#[test]
fn solo_png_jpeg_y_webp() {
    for declarado in ["image/gif", "application/pdf", "text/html", "image/svg+xml", ""] {
        assert_eq!(
            Captura::nueva(declarado, PNG.to_vec()),
            malo("debe ser una imagen PNG, JPEG o WEBP"),
            "{declarado:?}"
        );
    }
}

#[test]
fn vacia_o_mas_grande_que_el_tope_no_se_acepta() {
    assert_eq!(Captura::nueva("image/png", vec![]), malo("está vacía"));
    let mut justo = PNG.to_vec();
    justo.resize(MAX_BYTES_CAPTURA, 0);
    assert!(
        Captura::nueva("image/png", justo.clone()).is_ok(),
        "borde: justo el tope"
    );
    justo.push(0);
    assert_eq!(Captura::nueva("image/png", justo), malo("pasa de 5 MiB"));
}
