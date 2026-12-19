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

pub(super) const CARRUSEL: &[u8] = include_bytes!("../../kit/web/compilado/carrusel.js");
pub(super) const UTILIDADES: &str = include_str!("../../kit/web/compilado/utilidades.css");
