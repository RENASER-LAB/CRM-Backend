//! La campaña: sus datos, su estado (`borrador` → `publicada` → `terminada`) y lo que falta para publicarla, como
//! `faltaParaPublicar` del frontend (R11). Los datos solo se editan en borrador (R5); el cuestionario sigue la regla de R7.

use crate::cuestionario::Registro;
use crate::error::{ErrorCampanas, dato};
use time::Date;

/// El estado de una campaña.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoCampana {
    Borrador,
    Publicada,
    Terminada,
}

impl EstadoCampana {
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Borrador => "borrador",
            Self::Publicada => "publicada",
            Self::Terminada => "terminada",
        }
    }

    pub fn desde_texto(t: &str) -> Option<Self> {
        match t {
            "borrador" => Some(Self::Borrador),
            "publicada" => Some(Self::Publicada),
            "terminada" => Some(Self::Terminada),
            _ => None,
        }
    }

    /// Publicar solo sale de borrador.
    pub fn publicar(self) -> Result<Self, ErrorCampanas> {
        match self {
            Self::Borrador => Ok(Self::Publicada),
            otro => Err(ErrorCampanas::Transicion {
                desde: otro.como_texto(),
                hacia: "publicada",
            }),
        }
    }

    /// Terminar solo sale de publicada: cierra el registro.
    pub fn terminar(self) -> Result<Self, ErrorCampanas> {
        match self {
            Self::Publicada => Ok(Self::Terminada),
            otro => Err(ErrorCampanas::Transicion {
                desde: otro.como_texto(),
                hacia: "terminada",
            }),
        }
    }
}

/// Los datos de una campaña que escribe una persona. Solo existen válidos: [`DatosCampana::nuevos`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosCampana {
    pub nombre: String,
    pub frase: Option<String>,
    pub inicia_en: Option<Date>,
    pub termina_en: Option<Date>,
    pub plantilla_confirmacion: Option<String>,
    pub id_externo: Option<String>,
}

impl DatosCampana {
    /// Nombre de 1 a 200 caracteres; frase de WhatsApp y plantilla de hasta 300 (vacías = sin); el fin no antes del inicio.
    /// Ningún texto lleva caracteres de control.
    pub fn nuevos(
        nombre: &str,
        frase: Option<&str>,
        inicia_en: Option<Date>,
        termina_en: Option<Date>,
        plantilla_confirmacion: Option<&str>,
        id_externo: Option<&str>,
    ) -> Result<Self, ErrorCampanas> {
        if id_externo
            .is_some_and(|id| !(1..=100).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(dato(
                "id_externo",
                "el identificador de Meta requiere de 1 a 100 dígitos",
            ));
        }
        let nombre = nombre.trim();
        if nombre.is_empty() || nombre.chars().count() > 200 || nombre.chars().any(char::is_control) {
            return Err(dato("nombre", "el nombre tiene de 1 a 200 caracteres"));
        }
        let opcional = |campo: &'static str, v: Option<&str>| -> Result<Option<String>, ErrorCampanas> {
            match v.map(str::trim).filter(|t| !t.is_empty()) {
                None => Ok(None),
                Some(t) if t.chars().count() <= 300 && !t.chars().any(char::is_control) => {
                    Ok(Some(t.to_owned()))
                }
                Some(_) => Err(dato(campo, "hasta 300 caracteres, sin caracteres de control")),
            }
        };
        if let (Some(i), Some(t)) = (inicia_en, termina_en)
            && t < i
        {
            return Err(dato("termina_en", "el fin no puede ser antes del inicio"));
        }
        Ok(Self {
            nombre: nombre.to_owned(),
            frase: opcional("frase", frase)?,
            inicia_en,
            termina_en,
            plantilla_confirmacion: opcional("plantilla_confirmacion", plantilla_confirmacion)?,
            id_externo: id_externo.map(str::to_owned),
        })
    }
}

/// Los datos de la campaña solo se editan en borrador (409 `campana_publicada`).
pub fn puede_editar_datos(estado: EstadoCampana) -> Result<(), ErrorCampanas> {
    if estado == EstadoCampana::Borrador {
        Ok(())
    } else {
        Err(ErrorCampanas::CampanaPublicada)
    }
}

/// Lo que se mira de la landing para publicar la campaña.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LandingParaPublicar {
    /// La forma de registro y el archivo distinguen el formulario de Meta del cuestionario aún sin página.
    pub registro: Registro,
    pub con_archivo: bool,
    /// La landing está Publicada (los seis pasos).
    pub publicada: bool,
    /// La casilla de consentimiento es válida y cubre al menos una finalidad por un canal.
    pub consentimiento: bool,
}

/// Exige consentimiento para toda landing. Solo el formulario de Meta sin archivo omite los seis pasos (A83).
/// Una campaña de WhatsApp puede prescindir de la landing.
pub fn falta_para_publicar(
    cuenta_conectada: bool,
    frase: Option<&str>,
    landing: Option<LandingParaPublicar>,
) -> Vec<String> {
    let mut motivos = Vec::new();
    if !cuenta_conectada {
        motivos.push("Conecta la cuenta que anuncia.".to_owned());
    }
    if frase.is_none_or(|f| f.trim().is_empty()) {
        motivos.push("Escribe la frase de WhatsApp.".to_owned());
    }
    if let Some(l) = landing {
        let solo_meta = l.registro == Registro::Formulario && !l.con_archivo;
        if !solo_meta && !l.publicada {
            motivos.push("La landing todavía no está Publicada: completa sus seis pasos.".to_owned());
        }
        if !l.consentimiento {
            motivos.push("La casilla de consentimiento no cubre ninguna finalidad por un canal.".to_owned());
        }
    }
    motivos
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use LandingParaPublicar as Landing;

    #[test]
    fn el_estado_avanza_solo_en_orden() {
        assert_eq!(EstadoCampana::Borrador.publicar(), Ok(EstadoCampana::Publicada));
        assert!(EstadoCampana::Publicada.publicar().is_err());
        assert_eq!(EstadoCampana::Publicada.terminar(), Ok(EstadoCampana::Terminada));
        assert!(EstadoCampana::Borrador.terminar().is_err());
        assert!(EstadoCampana::Terminada.publicar().is_err());
    }

    #[test]
    fn los_datos_de_una_campana_publicada_no_se_editan() {
        // Aceptación: 024-A2
        assert!(puede_editar_datos(EstadoCampana::Borrador).is_ok());
        assert_eq!(
            puede_editar_datos(EstadoCampana::Publicada),
            Err(ErrorCampanas::CampanaPublicada)
        );
        assert_eq!(
            puede_editar_datos(EstadoCampana::Terminada),
            Err(ErrorCampanas::CampanaPublicada)
        );
    }

    #[test]
    fn los_datos_se_validan() {
        let date = |d: u8| Date::from_calendar_date(2026, time::Month::December, d).unwrap();
        assert!(DatosCampana::nuevos("  ", None, None, None, None, None).is_err());
        assert!(DatosCampana::nuevos(&"n".repeat(201), None, None, None, None, None).is_err());
        assert!(DatosCampana::nuevos("Taller", Some(&"f".repeat(301)), None, None, None, None).is_err());
        assert!(DatosCampana::nuevos("Taller", None, Some(date(2)), Some(date(1)), None, None).is_err());
        assert!(DatosCampana::nuevos("Taller", None, None, None, None, Some("1/2")).is_err());
        let d = DatosCampana::nuevos(" Taller ", Some(" "), None, None, None, None).unwrap();
        assert_eq!((d.nombre.as_str(), d.frase), ("Taller", None));
    }

    /// Contrasta los dos modos de registro con y sin archivo al llamar a `falta_para_publicar`.
    #[test]
    fn falta_para_publicar_da_los_motivos() {
        // Aceptación: 024-A3
        // Aceptación: 024-A44
        // Aceptación: 024-A83
        let lista = Landing {
            registro: Registro::Cuestionario,
            con_archivo: true,
            publicada: true,
            consentimiento: true,
        };
        assert!(falta_para_publicar(true, Some("Hola"), Some(lista)).is_empty());
        assert!(
            falta_para_publicar(true, Some("Hola"), None).is_empty(),
            "solo por WhatsApp"
        );
        let sin_pasos = Landing {
            publicada: false,
            ..lista
        };
        assert_eq!(falta_para_publicar(true, Some("Hola"), Some(sin_pasos)).len(), 1);
        let sin_casilla = Landing {
            consentimiento: false,
            ..lista
        };
        assert_eq!(
            falta_para_publicar(true, Some("Hola"), Some(sin_casilla)).len(),
            1
        );
        let sin_archivo = Landing {
            con_archivo: false,
            ..sin_pasos
        };
        assert_eq!(
            falta_para_publicar(true, Some("Hola"), Some(sin_archivo)).len(),
            1
        );
        let formulario = Landing {
            registro: Registro::Formulario,
            ..sin_pasos
        };
        assert_eq!(falta_para_publicar(true, Some("Hola"), Some(formulario)).len(), 1);
        let solo_meta = Landing {
            con_archivo: false,
            ..formulario
        };
        assert!(falta_para_publicar(true, Some("Hola"), Some(solo_meta)).is_empty());
        assert_eq!(falta_para_publicar(false, None, None).len(), 2);
    }
}
