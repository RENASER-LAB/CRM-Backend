//! Los dominios del ensayo se habilitan al arrancar y solo en una dirección local.
use super::{ErrorConfig, SocketAddr};
use kernel::{EmpresaId, MarcaId};
use std::collections::BTreeMap;
use uuid::Uuid;

const VARIABLE: &str = "CRM_DOMINIOS_LOCALES";

#[derive(Clone)]
pub struct DominiosLocales {
    pub puerto: u16,
    sitios: BTreeMap<String, (EmpresaId, MarcaId)>,
}

impl DominiosLocales {
    /// Cada entrada es host=empresa:marca. La URL de visita nunca decide los identificadores.
    pub fn leer(texto: &str, direccion: SocketAddr) -> Result<Self, ErrorConfig> {
        let error = || {
            ErrorConfig::Invalida(
                VARIABLE,
                "se requiere bucle local y una asignación única host.localhost=empresa:marca".into(),
            )
        };
        if !direccion.ip().is_loopback() || direccion.port() == 0 {
            return Err(error());
        }
        let mut sitios = BTreeMap::new();
        for entrada in texto.split(',') {
            let (nombre, ids) = entrada.trim().split_once('=').ok_or_else(error)?;
            let (empresa, marca) = ids.split_once(':').ok_or_else(error)?;
            let host = nombre.to_ascii_lowercase();
            let valido = host.len() <= 253
                && host.ends_with(".localhost")
                && host.split('.').all(|s| {
                    !s.is_empty()
                        && s.len() <= 63
                        && !s.starts_with('-')
                        && !s.ends_with('-')
                        && s.bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                });
            let id = |s: &str| {
                Uuid::parse_str(s)
                    .ok()
                    .filter(|id| !id.is_nil())
                    .ok_or_else(error)
            };
            let par = (EmpresaId::desde(id(empresa)?), MarcaId::desde(id(marca)?));
            if !valido || sitios.insert(host, par).is_some() {
                return Err(error());
            }
        }
        Ok(Self {
            puerto: direccion.port(),
            sitios,
        })
    }

    /// Una coincidencia exacta autoriza consultar solo la empresa y marca asignadas.
    pub fn asignacion(&self, nombre: &str) -> Option<(EmpresaId, MarcaId)> {
        self.sitios.get(nombre).copied()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Evita exponer el modo de prueba a la red o habilitar un mismo host dos veces.
    #[test]
    fn solo_bucle_local_y_asignaciones_unicas() {
        // Seguridad: se rechazan comodines y redes no locales antes de conectar a la base.
        let local = SocketAddr::from(([127, 0, 0, 1], 5000));
        let par = format!("{}:{}", Uuid::now_v7(), Uuid::now_v7());
        let activa = format!("taller.localhost={par}");
        assert!(DominiosLocales::leer(&activa, local).is_ok());
        assert!(DominiosLocales::leer(&activa, SocketAddr::from(([0, 0, 0, 0], 5000))).is_err());
        for sitio in [
            "localhost",
            "*.localhost",
            "taller.localhost.ejemplo",
            "@x.localhost",
            "a..localhost",
        ] {
            assert!(DominiosLocales::leer(&format!("{sitio}={par}"), local).is_err());
        }
        assert!(DominiosLocales::leer(&format!("{activa},TALLER.localhost={par}"), local).is_err());
    }
}
