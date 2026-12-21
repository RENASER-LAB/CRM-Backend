//! El cuestionario de una landing con las reglas de hoy (`landing-service/contratos/src/cuestionario.ts`): diez tipos de pregunta,
//! opciones que descalifican y suman puntos, puntaje mínimo y filtro. [`validar_cuestionario`] revisa la forma (el paso 1 pide
//! nombre y WhatsApp), [`validar_respuesta`] cada respuesta que llega por la landing y [`calificar`] decide en el servidor.

use crate::error::{ErrorCampanas, dato};
use kernel::PreguntaId;
use std::collections::{BTreeMap, HashSet};

/// Largo máximo de una etiqueta, una ayuda, una palabra o el texto de una opción.
const TEXTO_MAX: usize = 500;
/// Largo máximo de una respuesta de texto corto y de cualquier otra respuesta.
const CORTO_MAX: usize = 300;
const LARGO_MAX: usize = 2_000;

/// Cómo se registra la persona en la landing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registro {
    /// Formulario corto de un paso.
    Formulario,
    /// Cuestionario por pasos.
    Cuestionario,
}

impl Registro {
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Formulario => "formulario",
            Self::Cuestionario => "cuestionario",
        }
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        match t {
            "formulario" => Some(Self::Formulario),
            "cuestionario" => Some(Self::Cuestionario),
            _ => None,
        }
    }
}

/// Los diez tipos de pregunta de `TIPOS_PREGUNTA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TipoPregunta {
    Nombre,
    Email,
    Whatsapp,
    TextoCorto,
    TextoLargo,
    OpcionUnica,
    OpcionMultiple,
    Sesion,
    Consentimiento,
    PalabraClave,
}

const TIPOS: [(TipoPregunta, &str); 10] = [
    (TipoPregunta::Nombre, "nombre"),
    (TipoPregunta::Email, "email"),
    (TipoPregunta::Whatsapp, "whatsapp"),
    (TipoPregunta::TextoCorto, "texto_corto"),
    (TipoPregunta::TextoLargo, "texto_largo"),
    (TipoPregunta::OpcionUnica, "opcion_unica"),
    (TipoPregunta::OpcionMultiple, "opcion_multiple"),
    (TipoPregunta::Sesion, "sesion"),
    (TipoPregunta::Consentimiento, "consentimiento"),
    (TipoPregunta::PalabraClave, "palabra_clave"),
];

impl TipoPregunta {
    pub fn como_texto(self) -> &'static str {
        TIPOS.iter().find(|(t, _)| *t == self).map_or("", |(_, s)| s)
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        TIPOS.iter().find(|(_, s)| *s == t).map(|(t, _)| *t)
    }

    /// ¿Lleva opciones? Solo las dos de opción.
    pub const fn con_opciones(self) -> bool {
        matches!(self, Self::OpcionUnica | Self::OpcionMultiple)
    }
}

/// Una opción de una pregunta: quien la elige suma `puntos` y, si `descalifica`, no pasa el filtro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opcion {
    pub texto: String,
    pub descalifica: bool,
    pub puntos: i32,
}

/// Una pregunta del cuestionario, ya con su id (`formulario_preguntas.id`). `retirada` marca la que se retiró al editarla
/// después de publicar (4.8): no sale en la página nueva, pero califica los envíos de la anterior.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pregunta {
    pub id: PreguntaId,
    pub paso: i16,
    pub orden: i16,
    pub etiqueta: String,
    pub tipo: TipoPregunta,
    pub obligatoria: bool,
    pub ayuda: Option<String>,
    pub palabra: Option<String>,
    pub opciones: Vec<Opcion>,
    pub retirada: bool,
}

impl Pregunta {
    /// Revisa una pregunta sola: etiqueta, paso y orden positivos, al menos 2 opciones solo en los tipos de opción y la palabra
    /// solo (y siempre) en `palabra_clave`.
    pub fn validar(&self) -> Result<(), ErrorCampanas> {
        texto_valido("preguntas.etiqueta", &self.etiqueta, true)?;
        if self.paso < 1 || self.orden < 1 {
            return Err(dato("preguntas.paso", "el paso y el orden empiezan en 1"));
        }
        if let Some(a) = &self.ayuda {
            texto_valido("preguntas.ayuda", a, false)?;
        }
        if self.tipo.con_opciones() {
            if self.opciones.len() < 2 {
                return Err(dato(
                    "preguntas.opciones",
                    format!("«{}» necesita al menos 2 opciones", self.etiqueta),
                ));
            }
            let mut vistas = HashSet::new();
            for o in &self.opciones {
                texto_valido("preguntas.opciones", &o.texto, true)?;
                if !vistas.insert(o.texto.as_str()) {
                    return Err(dato("preguntas.opciones", "una opción está repetida"));
                }
            }
        } else if !self.opciones.is_empty() {
            return Err(dato(
                "preguntas.opciones",
                "solo las preguntas de opción llevan opciones",
            ));
        }
        match (&self.palabra, self.tipo == TipoPregunta::PalabraClave) {
            (Some(p), true) => texto_valido("preguntas.palabra", p, true),
            (None, true) => Err(dato(
                "preguntas.palabra",
                format!("«{}» necesita la palabra de confirmación", self.etiqueta),
            )),
            (Some(_), false) => Err(dato("preguntas.palabra", "solo palabra_clave lleva palabra")),
            (None, false) => Ok(()),
        }
    }
}

/// Un texto de 1 (si es obligatorio) a 500 caracteres, sin caracteres de control.
fn texto_valido(campo: &'static str, t: &str, obligatorio: bool) -> Result<(), ErrorCampanas> {
    let n = t.trim().chars().count();
    if (obligatorio && n == 0) || n > TEXTO_MAX || t.chars().any(char::is_control) {
        return Err(dato(campo, "de 1 a 500 caracteres, sin caracteres de control"));
    }
    Ok(())
}

/// Revisa el cuestionario activo entero: cada pregunta, pasos seguidos desde 1, `orden` sin repetir y el paso 1 con nombre y
/// WhatsApp (la casilla también va ahí, R38, pero la pone el motor de la página). Un formulario corto es de un solo paso.
pub fn validar_cuestionario(registro: Registro, preguntas: &[Pregunta]) -> Result<(), ErrorCampanas> {
    let activas: Vec<&Pregunta> = preguntas.iter().filter(|p| !p.retirada).collect();
    let mut ordenes = HashSet::new();
    for p in &activas {
        p.validar()?;
        if !ordenes.insert(p.orden) {
            return Err(dato("preguntas.orden", "dos preguntas tienen el mismo orden"));
        }
    }
    let pasos: std::collections::BTreeSet<i16> = activas.iter().map(|p| p.paso).collect();
    if pasos.iter().copied().ne(1..=pasos.len() as i16) {
        return Err(dato("preguntas.paso", "los pasos van seguidos desde el 1"));
    }
    if registro == Registro::Formulario && pasos.len() > 1 {
        return Err(dato("preguntas.paso", "el formulario corto es de un solo paso"));
    }
    let en_paso_1: HashSet<TipoPregunta> = activas.iter().filter(|p| p.paso == 1).map(|p| p.tipo).collect();
    if !en_paso_1.contains(&TipoPregunta::Nombre) || !en_paso_1.contains(&TipoPregunta::Whatsapp) {
        return Err(dato("preguntas", "El paso 1 debe pedir el nombre y el WhatsApp"));
    }
    Ok(())
}

/// Sin tildes, con los espacios juntos y en mayúsculas, como `normalizar` de `comunes.ts`.
pub fn normalizar(s: &str) -> String {
    let sin_tildes: String = s
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' | 'Á' | 'À' | 'Ä' | 'Â' => 'a',
            'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' | 'Ó' | 'Ò' | 'Ö' | 'Ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
            'ñ' | 'Ñ' => 'n',
            otro => otro,
        })
        .collect();
    sin_tildes
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

/// `"987 654 321"` → `"+51987654321"`, como `telefonoE164` de hoy (pregunta 12): solo dígitos; con `51` y 11 dígitos se deja,
/// si no se toman los últimos 9 y se les pone `51`.
pub fn telefono_e164(v: &str) -> String {
    let d: String = v.chars().filter(char::is_ascii_digit).collect();
    if d.starts_with("51") && d.len() == 11 {
        format!("+{d}")
    } else {
        let desde = d.len().saturating_sub(9);
        format!("+51{}", &d[desde..])
    }
}

/// ¿Es un correo con la forma `algo@algo.algo` sin espacios? La misma expresión de `validarRespuesta`.
fn es_correo(v: &str) -> bool {
    if v.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, dominio)) = v.split_once('@') else {
        return false;
    };
    if local.is_empty() || dominio.contains('@') {
        return false;
    }
    matches!(dominio.rsplit_once('.'), Some((a, b)) if !a.is_empty() && !b.is_empty())
}

/// Revisa una respuesta contra su pregunta, como `validarRespuesta` (vacía y obligatoria; correo; WhatsApp de 9 dígitos; palabra
/// exacta sin tildes ni mayúsculas) más lo que pide el servidor: que las opciones existan, una sola en `opcion_unica`, y largos
/// con tope. Devuelve el motivo en palabras simples.
pub fn validar_respuesta(q: &Pregunta, valores: &[String]) -> Result<(), String> {
    let llenos: Vec<&str> = valores
        .iter()
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .collect();
    if llenos.is_empty() {
        return if q.obligatoria {
            Err("Este dato es obligatorio.".into())
        } else {
            Ok(())
        };
    }
    let tope = if q.tipo == TipoPregunta::TextoLargo {
        LARGO_MAX
    } else {
        CORTO_MAX
    };
    if llenos
        .iter()
        .any(|v| v.chars().count() > tope || v.chars().any(char::is_control))
    {
        return Err("La respuesta es demasiado larga.".into());
    }
    if !matches!(q.tipo, TipoPregunta::OpcionMultiple) && llenos.len() > 1 {
        return Err("Esta pregunta lleva una sola respuesta.".into());
    }
    let v = llenos[0];
    match q.tipo {
        TipoPregunta::Email if !es_correo(v) => Err("Revisa el correo: falta algo.".into()),
        TipoPregunta::Whatsapp => {
            let d: String = v.chars().filter(char::is_ascii_digit).collect();
            let sin_pais = d.strip_prefix("51").filter(|r| r.len() == 9).unwrap_or(&d);
            if sin_pais.len() == 9 {
                Ok(())
            } else {
                Err("El WhatsApp debe tener 9 dígitos.".into())
            }
        }
        TipoPregunta::PalabraClave
            if normalizar(v) != normalizar(q.palabra.as_deref().unwrap_or_default()) =>
        {
            Err(format!(
                "Escribe exactamente: {}",
                q.palabra.as_deref().unwrap_or_default()
            ))
        }
        TipoPregunta::OpcionUnica | TipoPregunta::OpcionMultiple
            if !llenos.iter().all(|e| q.opciones.iter().any(|o| o.texto == *e)) =>
        {
            Err("Elige una de las opciones.".into())
        }
        _ => Ok(()),
    }
}

/// El resultado de calificar un envío completo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calificacion {
    pub calificado: bool,
    pub puntaje: i32,
    pub descalificado_por: Option<PreguntaId>,
}

/// Como `calificar` de hoy: suma los puntos de las opciones elegidas y anota la primera pregunta cuya opción descalifica.
/// Calificado = ninguna opción que descalifique y puntaje ≥ mínimo. Sin `filtro` (o en un formulario corto, que lo pasa en
/// `false`) todo registro completo califica.
pub fn calificar(
    preguntas: &[Pregunta],
    respuestas: &BTreeMap<PreguntaId, Vec<String>>,
    filtro: bool,
    puntaje_minimo: Option<i32>,
) -> Calificacion {
    let mut puntaje = 0i32;
    let mut descalificado_por = None;
    for q in preguntas.iter().filter(|q| q.tipo.con_opciones()) {
        let elegidas = respuestas.get(&q.id).map(Vec::as_slice).unwrap_or_default();
        for o in q
            .opciones
            .iter()
            .filter(|o| elegidas.iter().any(|e| e.trim() == o.texto))
        {
            puntaje = puntaje.saturating_add(o.puntos);
            if o.descalifica && descalificado_por.is_none() {
                descalificado_por = Some(q.id);
            }
        }
    }
    if !filtro {
        return Calificacion {
            calificado: true,
            puntaje,
            descalificado_por: None,
        };
    }
    let alcanza = puntaje_minimo.is_none_or(|m| puntaje >= m);
    Calificacion {
        calificado: descalificado_por.is_none() && alcanza,
        puntaje,
        descalificado_por,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    fn p(paso: i16, orden: i16, tipo: TipoPregunta) -> Pregunta {
        Pregunta {
            id: PreguntaId::desde(Uuid::now_v7()),
            paso,
            orden,
            etiqueta: format!("P{orden}"),
            tipo,
            obligatoria: true,
            ayuda: None,
            palabra: (tipo == TipoPregunta::PalabraClave).then(|| "Acepto".to_owned()),
            opciones: Vec::new(),
            retirada: false,
        }
    }

    fn con_opciones(mut q: Pregunta, opciones: &[(&str, bool, i32)]) -> Pregunta {
        q.opciones = opciones
            .iter()
            .map(|(t, d, pts)| Opcion {
                texto: (*t).into(),
                descalifica: *d,
                puntos: *pts,
            })
            .collect();
        q
    }

    fn base() -> Vec<Pregunta> {
        vec![p(1, 1, TipoPregunta::Nombre), p(1, 2, TipoPregunta::Whatsapp)]
    }

    #[test]
    fn el_paso_1_pide_nombre_y_whatsapp_y_los_pasos_van_seguidos() {
        assert!(validar_cuestionario(Registro::Cuestionario, &base()).is_ok());
        assert!(validar_cuestionario(Registro::Cuestionario, &[p(1, 1, TipoPregunta::Nombre)]).is_err());
        let mut salto = base();
        salto.push(p(3, 3, TipoPregunta::TextoCorto));
        assert!(validar_cuestionario(Registro::Cuestionario, &salto).is_err());
        let mut dos = base();
        dos.push(p(2, 3, TipoPregunta::TextoCorto));
        assert!(validar_cuestionario(Registro::Cuestionario, &dos).is_ok());
        assert!(validar_cuestionario(Registro::Formulario, &dos).is_err());
        let mut repetido = base();
        repetido.push(p(1, 2, TipoPregunta::Email));
        assert!(validar_cuestionario(Registro::Cuestionario, &repetido).is_err());
    }

    #[test]
    fn opciones_y_palabra_solo_donde_van() {
        assert!(p(1, 1, TipoPregunta::OpcionUnica).validar().is_err());
        let una = con_opciones(p(1, 1, TipoPregunta::OpcionUnica), &[("Sí", false, 1)]);
        assert!(una.validar().is_err());
        let ok = con_opciones(
            p(1, 1, TipoPregunta::OpcionMultiple),
            &[("A", false, 1), ("B", true, 0)],
        );
        assert!(ok.validar().is_ok());
        let mal = con_opciones(
            p(1, 1, TipoPregunta::TextoCorto),
            &[("A", false, 1), ("B", false, 0)],
        );
        assert!(mal.validar().is_err());
        let mut sin = p(1, 1, TipoPregunta::PalabraClave);
        sin.palabra = None;
        assert!(sin.validar().is_err());
        let mut de_mas = p(1, 1, TipoPregunta::Email);
        de_mas.palabra = Some("x".into());
        assert!(de_mas.validar().is_err());
    }

    #[test]
    fn las_respuestas_se_validan_como_hoy() {
        let v = |q: &Pregunta, s: &[&str]| {
            validar_respuesta(q, &s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>())
        };
        let email = p(1, 1, TipoPregunta::Email);
        assert!(v(&email, &["a@b.co"]).is_ok());
        assert!(v(&email, &["a@b"]).is_err());
        assert!(v(&email, &["a b@c.co"]).is_err());
        assert!(v(&email, &[]).is_err(), "obligatoria");
        let w = p(1, 1, TipoPregunta::Whatsapp);
        for bueno in ["987654321", "987 654 321", "+51 987654321", "51987654321"] {
            assert!(v(&w, &[bueno]).is_ok(), "{bueno}");
        }
        for malo in ["98765432", "1987654321"] {
            assert!(v(&w, &[malo]).is_err(), "{malo}");
        }
        let palabra = p(1, 1, TipoPregunta::PalabraClave);
        assert!(v(&palabra, &["  acepto "]).is_ok());
        assert!(v(&palabra, &["ACEPTÓ"]).is_ok(), "sin tildes");
        assert!(v(&palabra, &["acepta"]).is_err());
        let op = con_opciones(
            p(1, 1, TipoPregunta::OpcionUnica),
            &[("A", false, 1), ("B", false, 2)],
        );
        assert!(v(&op, &["A"]).is_ok());
        assert!(v(&op, &["C"]).is_err(), "la opción no existe");
        assert!(v(&op, &["A", "B"]).is_err(), "una sola");
        let mut libre = p(1, 1, TipoPregunta::TextoCorto);
        libre.obligatoria = false;
        assert!(v(&libre, &[]).is_ok());
        assert!(v(&libre, &[&"x".repeat(301)]).is_err());
        assert!(v(&libre, &["a\u{0}b"]).is_err());
    }

    #[test]
    fn calificar_sigue_los_casos_de_cuestionario_ts() {
        let q1 = con_opciones(
            p(2, 3, TipoPregunta::OpcionUnica),
            &[("Sí", false, 3), ("No", true, 0)],
        );
        let q2 = con_opciones(
            p(2, 4, TipoPregunta::OpcionMultiple),
            &[("A", false, 2), ("B", false, 1)],
        );
        let qs = vec![q1.clone(), q2.clone()];
        let r = |a: &[&str], b: &[&str]| {
            BTreeMap::from([
                (q1.id, a.iter().map(|x| (*x).to_owned()).collect()),
                (q2.id, b.iter().map(|x| (*x).to_owned()).collect()),
            ])
        };
        let c = calificar(&qs, &r(&["Sí"], &["A", "B"]), true, Some(5));
        assert_eq!(
            c,
            Calificacion {
                calificado: true,
                puntaje: 6,
                descalificado_por: None
            }
        );
        let c = calificar(&qs, &r(&["No"], &["A"]), true, None);
        assert!(!c.calificado);
        assert_eq!(c.descalificado_por, Some(q1.id));
        assert!(
            !calificar(&qs, &r(&["Sí"], &[]), true, Some(5)).calificado,
            "no alcanza el mínimo"
        );
        let sin_filtro = calificar(&qs, &r(&["No"], &[]), false, Some(50));
        assert!(sin_filtro.calificado);
        assert_eq!(sin_filtro.descalificado_por, None);
    }

    #[test]
    fn el_telefono_se_normaliza_como_hoy() {
        assert_eq!(telefono_e164("987 654 321"), "+51987654321");
        assert_eq!(telefono_e164("+51 987-654-321"), "+51987654321");
        assert_eq!(telefono_e164("0051987654321"), "+51987654321");
    }
}
