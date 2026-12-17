//! La regla de una dirección web que escribe una persona (un enlace de pago, el de una sesión virtual, el del grupo de WhatsApp):
//! `http://` o `https://`, sin espacios ni caracteres de control y de hasta [`MAX_ENLACE`] caracteres. Así un `javascript:` o
//! un `data:` nunca se guarda. La usan los dominios de ventas (`EnlacePago`) y eventos (fecha y grupo).

/// La dirección más larga que se acepta, en caracteres.
pub const MAX_ENLACE: usize = 2000;

/// ¿Es una dirección web que se puede guardar? Recibe el texto ya sin espacios a los lados.
pub fn es_enlace_web(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.chars().count() <= MAX_ENLACE
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn solo_http_o_https_sin_espacios_y_con_tope() {
        assert!(es_enlace_web("https://pagos.example/abc"));
        assert!(es_enlace_web("http://chat.whatsapp.com/xyz"));
        for malo in [
            "javascript:alert(1)",
            "data:text/html,hola",
            "ftp://x.example",
            "https://a b.example",
            "https://x.example/\u{7}",
            "",
        ] {
            assert!(!es_enlace_web(malo), "{malo}");
        }
        let justo = format!("https://{}", "a".repeat(MAX_ENLACE - 8));
        assert!(es_enlace_web(&justo));
        assert!(!es_enlace_web(&format!("{justo}a")));
    }
}
