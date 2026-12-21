//! Reglas de autenticación e identidad de avisos de Meta (024-R31). No interpreta JSON ni abre conexiones.

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

/// Prepara el HMAC usado tanto en el desafío como en el aviso. Una clave vacía deshabilita el receptor.
fn mac(clave: &[u8], datos: &[u8]) -> Option<Hmac<Sha256>> {
    if clave.is_empty() {
        return None;
    }
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(clave).ok()?;
    mac.update(datos);
    Some(mac)
}

/// Comprueba el token con etiquetas de longitud fija y solo permite reflejar el entero de suscripción.
pub fn reto_valido(clave: &[u8], esperado: &str, token: &str, modo: &str, reto: &str) -> bool {
    if modo != "subscribe" || esperado.is_empty() || !identificador(reto, 10) {
        return false;
    }
    let (Some(a), Some(b)) = (mac(clave, esperado.as_bytes()), mac(clave, token.as_bytes())) else {
        return false;
    };
    a.verify_slice(&b.finalize().into_bytes()).is_ok()
}

/// Exige el prefijo y exactamente 32 bytes en hexadecimal. Verifica el cuerpo original antes de separarlo.
pub fn firma_valida(clave: &[u8], firma: &str, cuerpo: &[u8]) -> bool {
    let Some(hexadecimal) = firma.strip_prefix("sha256=") else {
        return false;
    };
    let mut bytes = [0_u8; 32];
    hex::decode_to_slice(hexadecimal, &mut bytes).is_ok()
        && mac(clave, cuerpo).is_some_and(|mac| mac.verify_slice(&bytes).is_ok())
}

/// Los ids de página, formulario y lead que usará Graph solo admiten dígitos ASCII.
pub fn identificador(texto: &str, maximo: usize) -> bool {
    (1..=maximo).contains(&texto.len()) && texto.bytes().all(|b| b.is_ascii_digit())
}

/// Separa la clave de avisos sin id de los identificadores numéricos de Lead Ads.
pub fn huella(contenido: &str) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(contenido.as_bytes())))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Rechaza reflejos de texto, secretos vacíos y tokens con el mismo prefijo.
    #[test]
    fn reto_solo_con_el_token_exacto() {
        // Aceptación: 024-A34
        // Seguridad: no se refleja texto ni un reto de otra operación.
        let valido = |token, reto| reto_valido(b"clave", "token", token, "subscribe", reto);
        assert!(valido("token", "1158201444"));
        assert!(!valido("tokenx", "12"));
        assert!(!valido("token", "12.0"));
        assert!(!valido("token", "12345678901"));
        assert!(!valido("token", ""));
        assert!(!reto_valido(b"", "token", "token", "subscribe", "2"));
        assert!(!reto_valido(b"clave", "", "", "subscribe", "2"));
        assert!(!reto_valido(b"clave", "token", "token", "otro", "2"));
    }

    /// Vector HMAC-SHA-256 de RFC 4231 §4.2 y alteraciones sobre la misma firma.
    #[test]
    fn firma_sobre_cada_byte() {
        // Aceptación: 024-A35
        // Seguridad: rechaza firma ajena, incompleta o sobre otro cuerpo.
        let firma = "sha256=b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7";
        let clave = [0x0b; 20];
        assert!(firma_valida(&clave, firma, b"Hi There"));
        assert!(!firma_valida(b"otra", firma, b"Hi There"));
        assert!(!firma_valida(&clave, firma, b"Hi there"));
        for invalida in ["", &firma[7..], &firma[..70], &format!("{firma}00")] {
            assert!(!firma_valida(&clave, invalida, b"Hi There"));
        }
    }
}
