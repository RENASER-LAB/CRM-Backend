//! El nombre de cada activo cambia cuando cambia su contenido. El ZIP y la URL comparten la misma ruta.
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Registra los bytes exactos que recibe el visitante. El adaptador de campañas verifica la misma huella al leerlos.
pub(crate) fn agregar(sitio: &mut BTreeMap<String, Vec<u8>>, nombre: &str, bytes: Vec<u8>) -> String {
    let huella = hex::encode(Sha256::digest(&bytes));
    let ruta = format!("v/{huella}/{nombre}");
    sitio.entry(ruta.clone()).or_insert(bytes);
    ruta
}

pub(crate) const CARRUSEL: &[u8] = include_bytes!("../../kit/web/compilado/carrusel.js");
pub(super) const UTILIDADES: &str = include_str!("../../kit/web/compilado/utilidades.css");

/// El tema y el acento validado se aplican antes de las variantes del kit en los dos modos.
pub(super) fn estilos(acento: Option<&str>, privada: bool) -> String {
    let fuentes = if privada {
        include_str!("../../kit/fuentes.css")
    } else {
        include_str!("../../kit/web/compilado/fuentes.css")
    };
    let mut css = format!("{}\n{fuentes}\n{UTILIDADES}\n", super::ESTILOS);
    if let Some(color) = acento {
        css.push_str(&format!(":root {{ --rn-acento: #{color}; }}\n"));
    }
    css.push_str(include_str!("../../kit/variantes.css"));
    css
}

pub(crate) const FUENTES: [(&str, &[u8]); 2] = [
    (
        "sitio/unbounded.woff2",
        include_bytes!("../../kit/web/compilado/unbounded.woff2"),
    ),
    (
        "sitio/hanken.woff2",
        include_bytes!("../../kit/web/compilado/hanken.woff2"),
    ),
];

/// Los únicos programas de una página son los incluidos en el binario. El usuario nunca aporta el nombre de un archivo.
pub(super) fn incorporar(sitio: &mut BTreeMap<String, Vec<u8>>, datos: &mut serde_json::Value, css: String) {
    datos["estilos"] = agregar(sitio, "sitio/estilos.css", css.into_bytes()).into();
    datos["motor"] = agregar(sitio, "sitio/motor.js", super::MOTOR.as_bytes().to_vec()).into();
    datos["carrusel"] = agregar(sitio, "sitio/carrusel.js", CARRUSEL.to_vec()).into();
    for (nombre, bytes) in FUENTES {
        agregar(sitio, nombre, bytes.to_vec());
    }
}
