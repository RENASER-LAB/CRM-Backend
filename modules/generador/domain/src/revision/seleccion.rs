use crate::{Dato, Referencia};
use std::collections::HashSet;
use uuid::Uuid;
/// Las claves del catálogo son nombres simples, ni direcciones ni rutas.
pub fn clave_valida(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// El catálogo se consulta después de descartar direcciones, órdenes repetidos y moldes ambiguos.
pub fn validar_seleccion(referencias: &[Referencia], videos: &[Uuid]) -> Result<(), Dato> {
    let mut unicas = HashSet::new();
    if referencias.iter().filter(|r| r.modo == "modelo").count() > 1
        || referencias.iter().any(|r| {
            !matches!(r.modo.as_str(), "modelo" | "inspiracion")
                || !clave_valida(&r.referencia)
                || !unicas.insert(&r.referencia)
        })
    {
        return Err(Dato(
            "referencias",
            "Elige referencias del catálogo sin repetir y un solo molde.",
        ));
    }
    if videos.iter().collect::<HashSet<_>>().len() != videos.len() {
        return Err(Dato("videos", "Elige los videos sin repetirlos."));
    }
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    /// Rechaza destinos arbitrarios antes de consultar siquiera el catálogo de la marca.
    #[test]
    fn solo_un_molde_sin_navegacion_externa() {
        // Aceptación: 033-R5 033-R6
        // Seguridad: nunca interpretar claves como URL, rutas locales o destinos internos.
        let molde = |s: &str| Referencia {
            referencia: s.to_owned(),
            modo: "modelo".into(),
        };
        assert!(validar_seleccion(&[molde("ejemplo")], &[]).is_ok());
        for clave in [
            "http://127.0.0.1/",
            "10.10.0.1",
            "//interno",
            "file:///tmp",
            "../otro",
            "::1",
        ] {
            assert!(validar_seleccion(&[molde(clave)], &[]).is_err());
        }
        assert!(validar_seleccion(&[molde("uno"), molde("dos")], &[]).is_err());
        assert!(validar_seleccion(&[], &[Uuid::nil(), Uuid::nil()]).is_err());
    }
}
