//! Las reglas de una búsqueda en la biblioteca: qué consulta vale y cuántos fragmentos se piden como máximo. Sin base de
//! datos ni reloj (ARCH-01, ARCH-05). Las usa `ServicioBiblioteca` de `ia-application` antes de tocar el almacén.

/// Cuántas letras o dígitos como mínimo tiene una consulta con sentido: menos que eso empareja casi todo o nada.
pub const MIN_CARACTERES_CONSULTA: usize = 3;
/// Cuántos caracteres de la consulta se usan; el resto se descarta (como el `left(…)` de n8n).
pub const MAX_CARACTERES_CONSULTA: usize = 500;
/// Tope de fragmentos por búsqueda: el agente no necesita más para citar, y cada uno entra en su contexto.
pub const MAX_FRAGMENTOS: u16 = 20;
/// Cuántos fragmentos de una misma fuente trae como máximo una búsqueda: así los resultados cubren varias fuentes (como WF-05
/// de n8n, que toma 2 por fuente).
pub const MAX_FRAGMENTOS_POR_FUENTE: u16 = 2;

/// Por qué una consulta no sirve para buscar. No es un fallo: la búsqueda responde «sin resultados».
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ErrorConsulta {
    #[error("la consulta está vacía")]
    Vacia,
    #[error("la consulta es demasiado corta")]
    Corta,
}

/// Una consulta ya limpia: sin espacios sobrantes ni caracteres de control, con letras o dígitos suficientes y recortada
/// a [`MAX_CARACTERES_CONSULTA`]. No puede existir una vacía o corta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consulta(String);

impl Consulta {
    /// Limpia `texto` (los caracteres de control pasan a espacio) y comprueba el mínimo de letras o dígitos. La usa la
    /// búsqueda antes de pedir nada al almacén.
    pub fn nueva(texto: &str) -> Result<Self, ErrorConsulta> {
        let limpio: String = texto
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let limpio = limpio.trim();
        if limpio.is_empty() {
            return Err(ErrorConsulta::Vacia);
        }
        if limpio.chars().filter(|c| c.is_alphanumeric()).count() < MIN_CARACTERES_CONSULTA {
            return Err(ErrorConsulta::Corta);
        }
        Ok(Self(limpio.chars().take(MAX_CARACTERES_CONSULTA).collect()))
    }

    /// El texto para la consulta SQL (siempre como parámetro, nunca pegado).
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Cuántos fragmentos se piden: siempre entre 1 y [`MAX_FRAGMENTOS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimiteBusqueda(u16);

impl LimiteBusqueda {
    /// Lleva lo pedido al rango válido: 0 pasa a 1 y lo que excede el tope pasa al tope.
    pub fn desde(pedido: u16) -> Self {
        Self(pedido.clamp(1, MAX_FRAGMENTOS))
    }

    /// El número para la consulta.
    pub const fn valor(self) -> u16 {
        self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_consulta_normal_se_limpia_y_se_conserva() {
        let c = Consulta::nueva("  delegar\ttareas\n al equipo ").unwrap();
        assert_eq!(c.como_texto(), "delegar tareas  al equipo");
    }

    #[test]
    fn una_consulta_vacia_o_de_espacios_no_vale() {
        assert_eq!(Consulta::nueva(""), Err(ErrorConsulta::Vacia));
        assert_eq!(Consulta::nueva(" \t\n "), Err(ErrorConsulta::Vacia));
    }

    #[test]
    fn una_consulta_corta_o_sin_letras_no_vale() {
        assert_eq!(Consulta::nueva("ab"), Err(ErrorConsulta::Corta));
        assert_eq!(Consulta::nueva(" a b "), Err(ErrorConsulta::Corta));
        assert_eq!(Consulta::nueva("!!! ??? ..."), Err(ErrorConsulta::Corta));
        assert!(Consulta::nueva("abc").is_ok(), "tres letras es el mínimo");
        assert!(
            Consulta::nueva("a-b-c").is_ok(),
            "cuentan las letras, no los signos"
        );
    }

    #[test]
    fn una_consulta_larga_se_recorta_sin_partir_un_caracter() {
        let larga = "á".repeat(MAX_CARACTERES_CONSULTA + 50);
        let c = Consulta::nueva(&larga).unwrap();
        assert_eq!(c.como_texto().chars().count(), MAX_CARACTERES_CONSULTA);
    }

    #[test]
    fn el_limite_se_acota_entre_uno_y_el_tope() {
        assert_eq!(LimiteBusqueda::desde(0).valor(), 1);
        assert_eq!(LimiteBusqueda::desde(5).valor(), 5);
        assert_eq!(LimiteBusqueda::desde(MAX_FRAGMENTOS).valor(), MAX_FRAGMENTOS);
        assert_eq!(LimiteBusqueda::desde(u16::MAX).valor(), MAX_FRAGMENTOS);
    }
}
