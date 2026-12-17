//! Los textos libres de un evento y de su fecha (quién dirige, el lugar) y sus enlaces (la sesión virtual, el grupo de
//! WhatsApp): se limpian, un texto en blanco es «sin dato», y tienen tope. Un enlace además tiene que ser `http` o `https`
//! ([`kernel::es_enlace_web`], la misma regla que el enlace de pago de ventas). Los usan [`crate::FechaEvento::nueva`] y los
//! comandos del evento.

use crate::error::ErrorEventos;

/// El texto libre más largo que se acepta (lugar, quién dirige), en caracteres.
pub const MAX_TEXTO: usize = 200;

/// Limpia un texto opcional: sin espacios a los lados; en blanco es `None`; más de [`MAX_TEXTO`] caracteres falla.
pub fn texto_corto(campo: &'static str, texto: Option<String>) -> Result<Option<String>, ErrorEventos> {
    let limpio = texto.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if limpio.as_ref().is_some_and(|t| t.chars().count() > MAX_TEXTO) {
        return Err(ErrorEventos::dato(
            campo,
            format!("debe tener hasta {MAX_TEXTO} caracteres"),
        ));
    }
    Ok(limpio)
}

/// Limpia un enlace opcional: en blanco es `None`; si hay, tiene que ser una dirección `http` o `https` válida.
pub fn enlace_web(campo: &'static str, texto: Option<String>) -> Result<Option<String>, ErrorEventos> {
    let limpio = texto.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if limpio.as_ref().is_some_and(|t| !kernel::es_enlace_web(t)) {
        return Err(ErrorEventos::dato(
            campo,
            format!(
                "debe ser una dirección http o https sin espacios, de hasta {} caracteres",
                kernel::MAX_ENLACE
            ),
        ));
    }
    Ok(limpio)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_texto_se_limpia_y_tiene_tope() {
        assert_eq!(
            texto_corto("lugar", Some("  Auditorio ".into())),
            Ok(Some("Auditorio".into()))
        );
        assert_eq!(texto_corto("lugar", Some("   ".into())), Ok(None));
        assert_eq!(
            texto_corto("lugar", Some("a".repeat(MAX_TEXTO))).map(|t| t.map(|t| t.len())),
            Ok(Some(MAX_TEXTO))
        );
        assert!(texto_corto("lugar", Some("a".repeat(MAX_TEXTO + 1))).is_err());
    }

    #[test]
    fn el_enlace_es_http_o_https_y_nunca_javascript() {
        // Seguridad: un enlace `javascript:` o `data:` no se guarda (lo vería el frontend como enlace)
        assert_eq!(
            enlace_web("enlace", Some(" https://meet.example/x ".into())),
            Ok(Some("https://meet.example/x".into()))
        );
        assert_eq!(enlace_web("enlace", Some(String::new())), Ok(None));
        for malo in [
            "javascript:alert(1)",
            "data:text/html,x",
            "www.example.com",
            "https://a b",
        ] {
            assert!(enlace_web("enlace", Some(malo.into())).is_err(), "{malo}");
        }
    }
}
