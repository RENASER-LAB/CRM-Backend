//! Lo que decide Coordinación (spec 023): la nota de una devolución, la decisión y las reglas de qué pasa siempre por ella
//! (`aprobacion_formatos` y el interruptor «Revisar todo»). La lógica de [`motivo_de_aprobacion`] es la del prototipo
//! (`piezas.ts:114-126`), sin los textos de pantalla: los pone el adaptador de entrada. Sin hora ni ids (ARCH-05).

use crate::error::ErrorPublicacion;
use std::collections::BTreeMap;

/// Tope de caracteres de la nota de una devolución: un texto libre corto, como un comentario de revisión.
pub const MAX_NOTA: usize = 1000;

/// Los formatos de una pieza que admite la base (`publicaciones.formato`). El agente produce solo tres, pero las reglas de
/// aprobación hablan de los cinco.
pub const FORMATOS_DE_PIEZA: [&str; 5] = ["carrusel", "imagen", "flyer", "leads", "reel"];

/// Los formatos que pasan por Coordinación mientras la empresa no cambie la regla (decisión del dueño, `piezas.ts:105-107`).
pub const FORMATOS_INICIALES: [&str; 3] = ["flyer", "leads", "reel"];

/// La nota con la que Coordinación devuelve una pieza: recortada, no vacía y de hasta [`MAX_NOTA`] caracteres (023-R3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nota(String);

impl Nota {
    /// Valida la nota: sin espacios a los lados, no vacía, sin NUL y dentro del tope.
    pub fn nueva(texto: &str) -> Result<Self, ErrorPublicacion> {
        let limpia = texto.trim();
        if limpia.is_empty() {
            return Err(ErrorPublicacion::dato(
                "nota",
                "escribe qué hay que cambiar para devolverla",
            ));
        }
        if limpia.contains('\0') {
            return Err(ErrorPublicacion::dato(
                "nota",
                "quita el carácter nulo de la nota",
            ));
        }
        if limpia.chars().count() > MAX_NOTA {
            return Err(ErrorPublicacion::Dato {
                campo: "nota",
                motivo: format!("usa hasta {MAX_NOTA} caracteres"),
            });
        }
        Ok(Self(limpia.to_owned()))
    }

    /// El texto de la nota.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Lo que decidió Coordinación (`publicacion_revisiones.decision`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Aprobada,
    Devuelta,
}

impl Decision {
    /// Texto tal como se guarda.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Aprobada => "aprobada",
            Self::Devuelta => "devuelta",
        }
    }
}

/// El formato tal como lo guarda la base, si es uno de [`FORMATOS_DE_PIEZA`]; otro texto es un dato inválido.
pub fn formato_de_pieza(texto: &str) -> Result<&'static str, ErrorPublicacion> {
    FORMATOS_DE_PIEZA
        .into_iter()
        .find(|f| *f == texto)
        .ok_or_else(|| ErrorPublicacion::dato("formato", "usa carrusel, imagen, flyer, leads o reel"))
}

/// Por qué una pieza pasa por Coordinación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoAprobacion {
    /// La empresa pide revisar todo.
    RevisarTodo,
    /// Su formato está marcado.
    Formato,
    /// Sale por un canal cuyo contenido siempre aprueba Coordinación (`canales.requiere_autorizacion`).
    Canal,
}

impl MotivoAprobacion {
    /// Código estable que viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::RevisarTodo => "revisar_todo",
            Self::Formato => "formato",
            Self::Canal => "canal",
        }
    }
}

/// Las reglas de una empresa: el interruptor «Revisar todo» y, por formato, si pasa por Coordinación. Un formato sin fila
/// toma su valor inicial ([`FORMATOS_INICIALES`]): así una empresa nueva funciona sin sembrar datos (023-R6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReglasAprobacion {
    revisar_todo: bool,
    por_formato: BTreeMap<&'static str, bool>,
}

impl ReglasAprobacion {
    /// Arma las reglas con lo guardado: el interruptor (sin fila, apagado) y las filas de formato que la empresa cambió. Un
    /// formato desconocido en las filas es un dato inválido.
    pub fn desde_guardado<'a>(
        revisar_todo: Option<bool>,
        filas: impl IntoIterator<Item = (&'a str, bool)>,
    ) -> Result<Self, ErrorPublicacion> {
        let mut por_formato = BTreeMap::new();
        for (formato, requiere) in filas {
            por_formato.insert(formato_de_pieza(formato)?, requiere);
        }
        Ok(Self {
            revisar_todo: revisar_todo.unwrap_or(false),
            por_formato,
        })
    }

    /// Si el interruptor «Revisar todo» está encendido.
    pub fn revisar_todo(&self) -> bool {
        self.revisar_todo
    }

    /// Si ese formato pasa siempre por Coordinación: lo guardado o, sin fila, su valor inicial.
    pub fn requiere_formato(&self, formato: &str) -> bool {
        self.por_formato
            .get(formato)
            .copied()
            .unwrap_or_else(|| FORMATOS_INICIALES.contains(&formato))
    }

    /// Los cinco formatos con su valor efectivo, en el orden de [`FORMATOS_DE_PIEZA`]. Lo muestran las consultas de reglas.
    pub fn formatos(&self) -> Vec<(&'static str, bool)> {
        FORMATOS_DE_PIEZA
            .into_iter()
            .map(|f| (f, self.requiere_formato(f)))
            .collect()
    }
}

/// Por qué la pieza de `formato` que sale por canales con esos `requiere_autorizacion` tiene que pasar por Coordinación; `None`
/// si puede salir directo (P1-A). El orden es el del prototipo: revisar todo, el formato y luego el canal.
pub fn motivo_de_aprobacion(
    reglas: &ReglasAprobacion,
    formato: &str,
    canales_que_requieren: impl IntoIterator<Item = bool>,
) -> Option<MotivoAprobacion> {
    if reglas.revisar_todo() {
        return Some(MotivoAprobacion::RevisarTodo);
    }
    if reglas.requiere_formato(formato) {
        return Some(MotivoAprobacion::Formato);
    }
    canales_que_requieren
        .into_iter()
        .any(|r| r)
        .then_some(MotivoAprobacion::Canal)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    // Aceptación: 023-R3
    #[test]
    fn la_nota_se_recorta_y_no_puede_quedar_vacia_ni_pasar_el_tope() {
        assert_eq!(
            Nota::nueva("  Cambia la foto  ").unwrap().como_texto(),
            "Cambia la foto"
        );
        for vacia in ["", "   ", "\n\t "] {
            assert!(Nota::nueva(vacia).is_err(), "{vacia:?}");
        }
        assert!(Nota::nueva("foto\0nueva").is_err());
        assert!(Nota::nueva(&"a".repeat(MAX_NOTA)).is_ok());
        assert!(Nota::nueva(&"a".repeat(MAX_NOTA + 1)).is_err());
    }

    #[test]
    fn la_decision_se_guarda_como_texto() {
        assert_eq!(Decision::Aprobada.como_texto(), "aprobada");
        assert_eq!(Decision::Devuelta.como_texto(), "devuelta");
    }

    // Aceptación: 023-R6
    #[test]
    fn sin_filas_pasan_flyer_leads_y_reel() {
        let r = ReglasAprobacion::desde_guardado(None, []).unwrap();
        assert!(!r.revisar_todo());
        assert_eq!(
            r.formatos(),
            vec![
                ("carrusel", false),
                ("imagen", false),
                ("flyer", true),
                ("leads", true),
                ("reel", true)
            ]
        );
    }

    #[test]
    fn la_fila_guardada_manda_sobre_el_valor_inicial() {
        let r =
            ReglasAprobacion::desde_guardado(Some(false), [("flyer", false), ("carrusel", true)]).unwrap();
        assert!(!r.requiere_formato("flyer"));
        assert!(r.requiere_formato("carrusel"));
        assert!(r.requiere_formato("reel"));
        assert!(ReglasAprobacion::desde_guardado(None, [("story", true)]).is_err());
    }

    #[test]
    fn el_motivo_sigue_el_orden_del_prototipo() {
        let iniciales = ReglasAprobacion::desde_guardado(None, []).unwrap();
        assert_eq!(motivo_de_aprobacion(&iniciales, "carrusel", [false, false]), None);
        assert_eq!(
            motivo_de_aprobacion(&iniciales, "carrusel", [false, true]),
            Some(MotivoAprobacion::Canal)
        );
        assert_eq!(
            motivo_de_aprobacion(&iniciales, "flyer", [true]),
            Some(MotivoAprobacion::Formato)
        );
        let todo = ReglasAprobacion::desde_guardado(Some(true), [("flyer", false)]).unwrap();
        assert_eq!(
            motivo_de_aprobacion(&todo, "imagen", []),
            Some(MotivoAprobacion::RevisarTodo)
        );
        // Al apagar «Revisar todo» vuelven los formatos que había (P16-A).
        let apagado = ReglasAprobacion::desde_guardado(Some(false), [("flyer", false)]).unwrap();
        assert_eq!(motivo_de_aprobacion(&apagado, "flyer", []), None);
    }

    #[test]
    fn solo_se_aceptan_los_cinco_formatos_de_la_base() {
        for f in FORMATOS_DE_PIEZA {
            assert_eq!(formato_de_pieza(f).unwrap(), f);
        }
        assert!(formato_de_pieza("story").is_err());
    }
}
