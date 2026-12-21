//! El perfil creativo de una marca: público, voz, paleta, tipografía, ofertas y referencias (041-R12). Es texto del equipo:
//! para el agente es dato, nunca instrucción. Lo usan guardar y leer el perfil y el armado del encargo del agente.

use crate::produccion::ErrorProduccion;
use kernel::{EmpresaId, MarcaId};

/// Largo máximo de cada campo del perfil, en caracteres.
pub const MAX_CAMPO_PERFIL: usize = 2000;

/// El perfil de una marca. Los campos van validados y recortados.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PerfilMarca {
    pub publico: String,
    pub voz: String,
    pub paleta: String,
    pub tipografia: String,
    pub ofertas: String,
    pub referencias: String,
}

/// Un campo opcional: recortado, sin controles (salvo salto de línea) y de hasta [`MAX_CAMPO_PERFIL`].
fn campo(nombre: &'static str, valor: &str) -> Result<String, ErrorProduccion> {
    let v = valor.trim();
    if v.chars().count() > MAX_CAMPO_PERFIL || v.chars().any(|c| c.is_control() && c != '\n') {
        return Err(ErrorProduccion::Dato {
            campo: nombre,
            motivo: format!("hasta {MAX_CAMPO_PERFIL} caracteres, sin controles"),
        });
    }
    Ok(v.to_owned())
}

impl PerfilMarca {
    /// Valida y arma el perfil; un campo vacío es válido (la marca aún no lo definió).
    pub fn nuevo(
        publico: &str,
        voz: &str,
        paleta: &str,
        tipografia: &str,
        ofertas: &str,
        referencias: &str,
    ) -> Result<Self, ErrorProduccion> {
        Ok(Self {
            publico: campo("publico", publico)?,
            voz: campo("voz", voz)?,
            paleta: campo("paleta", paleta)?,
            tipografia: campo("tipografia", tipografia)?,
            ofertas: campo("ofertas", ofertas)?,
            referencias: campo("referencias", referencias)?,
        })
    }

    /// El perfil como texto para el agente (vacío si no hay nada): una línea por campo con contenido.
    pub fn como_texto(&self) -> String {
        [
            ("Público", &self.publico),
            ("Voz", &self.voz),
            ("Paleta", &self.paleta),
            ("Tipografía", &self.tipografia),
            ("Ofertas", &self.ofertas),
            ("Referencias", &self.referencias),
        ]
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("\n")
    }
}

/// A qué marca de qué empresa pertenece un perfil guardado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuenoPerfil {
    pub empresa: EmpresaId,
    pub marca: MarcaId,
}
