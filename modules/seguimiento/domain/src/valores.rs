//! Valores del seguimiento que se validan al construirse: las etapas, el motivo de pérdida, el origen, el canal de una tarea
//! y el tipo y el texto de una interacción. Los usan `oportunidad`, `interaccion` y `cadencia`; no existen inválidos.

/// Un dato que no cumple su regla: qué campo y por qué.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{campo}: {motivo}")]
pub struct ErrorDato {
    pub campo: &'static str,
    pub motivo: String,
}

/// Una etapa del embudo. El movimiento entre etapas es libre (decisión del dueño, 018-R8): se puede ir a cualquiera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Etapa {
    Nuevo,
    Contactado,
    Inscrito,
    Asistio,
    Cliente,
    Perdido,
}

impl Etapa {
    /// Las seis etapas, en el orden del embudo y del kanban.
    pub const TODAS: [Etapa; 6] = [
        Self::Nuevo,
        Self::Contactado,
        Self::Inscrito,
        Self::Asistio,
        Self::Cliente,
        Self::Perdido,
    ];

    /// El texto estable que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Nuevo => "nuevo",
            Self::Contactado => "contactado",
            Self::Inscrito => "inscrito",
            Self::Asistio => "asistio",
            Self::Cliente => "cliente",
            Self::Perdido => "perdido",
        }
    }

    /// Lee una etapa por su texto exacto; otra cosa es un dato inválido del campo `etapa`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        Self::TODAS
            .into_iter()
            .find(|e| e.como_texto() == texto)
            .ok_or_else(|| ErrorDato {
                campo: "etapa",
                motivo: "debe ser nuevo, contactado, inscrito, asistio, cliente o perdido".into(),
            })
    }

    /// ¿Ya no hay nada que atender? `cliente` y `perdido` cierran la oportunidad (siempre «al día» y sin pasos vencidos).
    pub const fn esta_cerrada(self) -> bool {
        matches!(self, Self::Cliente | Self::Perdido)
    }

    /// ¿Cuenta como inscrita en los indicadores? Inscrito, asistió y cliente (como `INSCRITAS` del frontend).
    pub const fn cuenta_como_inscrita(self) -> bool {
        matches!(self, Self::Inscrito | Self::Asistio | Self::Cliente)
    }
}

/// Por qué se perdió una oportunidad: de 3 a 300 caracteres, sin espacios de más ni caracteres de control. Lo pide
/// `CambioDeEtapa` solo para `perdido`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MotivoPerdida(String);

impl MotivoPerdida {
    pub const MIN: usize = 3;
    pub const MAX: usize = 300;

    /// Limpia (quita espacios al borde y junta los repetidos) y revisa el largo y que no haya caracteres de control.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        let largo = limpio.chars().count();
        if !(Self::MIN..=Self::MAX).contains(&largo) || limpio.chars().any(char::is_control) {
            return Err(ErrorDato {
                campo: "motivo_perdida",
                motivo: format!("debe tener entre {} y {} caracteres", Self::MIN, Self::MAX),
            });
        }
        Ok(Self(limpio))
    }

    /// El texto ya limpio.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// De dónde llegó la persona (la columna `origen` de `leads`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origen {
    Landing,
    FormularioMeta,
    ClicWhatsapp,
    Whatsapp,
    Importacion,
}

impl Origen {
    const TODOS: [Origen; 5] = [
        Self::Landing,
        Self::FormularioMeta,
        Self::ClicWhatsapp,
        Self::Whatsapp,
        Self::Importacion,
    ];

    /// El texto estable que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Landing => "landing",
            Self::FormularioMeta => "formulario_meta",
            Self::ClicWhatsapp => "clic_whatsapp",
            Self::Whatsapp => "whatsapp",
            Self::Importacion => "importacion",
        }
    }

    /// Lee un origen por su texto exacto; otra cosa es un dato inválido del campo `origen`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        Self::TODOS
            .into_iter()
            .find(|o| o.como_texto() == texto)
            .ok_or_else(|| ErrorDato {
                campo: "origen",
                motivo: "debe ser landing, formulario_meta, clic_whatsapp, whatsapp o importacion".into(),
            })
    }
}

/// Por dónde se hace una tarea de seguimiento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanalTarea {
    Whatsapp,
    Llamada,
    Correo,
}

impl CanalTarea {
    /// El texto estable que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Whatsapp => "whatsapp",
            Self::Llamada => "llamada",
            Self::Correo => "correo",
        }
    }

    /// Lee un canal por su texto exacto; `None` si no es uno de los tres (la base no deja guardar otro). La usa el adaptador
    /// al leer una tarea.
    pub fn desde_texto(texto: &str) -> Option<Self> {
        [Self::Whatsapp, Self::Llamada, Self::Correo]
            .into_iter()
            .find(|c| c.como_texto() == texto)
    }
}

/// Qué tipo de interacción con la persona se registra a mano.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoInteraccion {
    Llamada,
    Nota,
    Correo,
    Whatsapp,
}

impl TipoInteraccion {
    /// El texto estable que se guarda en la base y viaja por la API.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Llamada => "llamada",
            Self::Nota => "nota",
            Self::Correo => "correo",
            Self::Whatsapp => "whatsapp",
        }
    }

    /// ¿Cuenta como haber atendido a la persona? Una llamada, un correo o un WhatsApp sí; una nota no, porque es algo que el
    /// equipo se anota a sí mismo (decisión del dueño, 2026-12-16). La usa [`crate::NuevaInteraccion::marca_atencion`].
    pub const fn cuenta_como_atencion(self) -> bool {
        !matches!(self, Self::Nota)
    }

    /// Lee un tipo por su texto exacto; otra cosa es un dato inválido del campo `tipo`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        [Self::Llamada, Self::Nota, Self::Correo, Self::Whatsapp]
            .into_iter()
            .find(|t| t.como_texto() == texto)
            .ok_or_else(|| ErrorDato {
                campo: "tipo",
                motivo: "debe ser llamada, nota, correo o whatsapp".into(),
            })
    }
}

/// Lo que se escribió en una interacción: de 1 a 2 000 caracteres. Admite saltos de línea y tabuladores, no otros caracteres
/// de control (la base tampoco guarda el carácter nulo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextoInteraccion(String);

impl TextoInteraccion {
    pub const MAX: usize = 2000;

    /// Quita los espacios y saltos del borde y revisa el largo y los caracteres de control.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let limpio = texto.trim();
        let largo = limpio.chars().count();
        let con_control = limpio
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'));
        if !(1..=Self::MAX).contains(&largo) || con_control {
            return Err(ErrorDato {
                campo: "texto",
                motivo: format!("debe tener entre 1 y {} caracteres", Self::MAX),
            });
        }
        Ok(Self(limpio.to_owned()))
    }

    /// El texto ya limpio.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_seis_etapas_van_y_vuelven_por_su_texto() {
        assert_eq!(Etapa::TODAS.len(), 6);
        for e in Etapa::TODAS {
            assert_eq!(Etapa::desde_texto(e.como_texto()), Ok(e));
        }
        for malo in ["", "Nuevo", "ganado", "nuevo ", "perdido\n"] {
            assert_eq!(Etapa::desde_texto(malo).unwrap_err().campo, "etapa", "{malo:?}");
        }
    }

    #[test]
    fn solo_cliente_y_perdido_cierran_y_tres_etapas_cuentan_como_inscritas() {
        let cerradas: Vec<_> = Etapa::TODAS.into_iter().filter(|e| e.esta_cerrada()).collect();
        assert_eq!(cerradas, vec![Etapa::Cliente, Etapa::Perdido]);
        let inscritas: Vec<_> = Etapa::TODAS
            .into_iter()
            .filter(|e| e.cuenta_como_inscrita())
            .collect();
        assert_eq!(inscritas, vec![Etapa::Inscrito, Etapa::Asistio, Etapa::Cliente]);
    }

    #[test]
    fn el_motivo_se_limpia_y_respeta_su_largo() {
        assert_eq!(
            MotivoPerdida::nuevo("  No   le   interesó ")
                .unwrap()
                .como_texto(),
            "No le interesó"
        );
        assert!(MotivoPerdida::nuevo("ab").is_err());
        assert!(MotivoPerdida::nuevo("   ").is_err());
        assert!(MotivoPerdida::nuevo(&"a".repeat(MotivoPerdida::MAX)).is_ok());
        assert!(MotivoPerdida::nuevo(&"a".repeat(MotivoPerdida::MAX + 1)).is_err());
        assert_eq!(MotivoPerdida::nuevo("ab").unwrap_err().campo, "motivo_perdida");
    }

    #[test]
    fn el_motivo_no_admite_caracteres_de_control() {
        for malo in ["caro\u{0}", "caro\u{7}", "caro\u{1b}[0m"] {
            assert!(MotivoPerdida::nuevo(malo).is_err(), "{malo:?}");
        }
        // Un salto de línea se junta como espacio: no es un carácter de control en el resultado.
        assert_eq!(
            MotivoPerdida::nuevo("muy\ncaro").unwrap().como_texto(),
            "muy caro"
        );
    }

    #[test]
    fn los_origenes_y_los_tipos_van_y_vuelven_por_su_texto() {
        for o in Origen::TODOS {
            assert_eq!(Origen::desde_texto(o.como_texto()), Ok(o));
        }
        assert_eq!(Origen::desde_texto("tiktok").unwrap_err().campo, "origen");
        for t in [
            TipoInteraccion::Llamada,
            TipoInteraccion::Nota,
            TipoInteraccion::Correo,
        ] {
            assert_eq!(TipoInteraccion::desde_texto(t.como_texto()), Ok(t));
        }
        assert_eq!(TipoInteraccion::desde_texto("sms").unwrap_err().campo, "tipo");
        assert_eq!(CanalTarea::Llamada.como_texto(), "llamada");
        assert_eq!(CanalTarea::desde_texto("correo"), Some(CanalTarea::Correo));
        assert_eq!(CanalTarea::desde_texto("sms"), None);
    }

    #[test]
    fn solo_una_llamada_un_correo_o_un_whatsapp_cuentan_como_atencion() {
        // Aceptación: 018-A15
        let cuentan: Vec<_> = [
            TipoInteraccion::Llamada,
            TipoInteraccion::Nota,
            TipoInteraccion::Correo,
            TipoInteraccion::Whatsapp,
        ]
        .into_iter()
        .filter(|t| t.cuenta_como_atencion())
        .collect();
        assert_eq!(
            cuentan,
            vec![
                TipoInteraccion::Llamada,
                TipoInteraccion::Correo,
                TipoInteraccion::Whatsapp
            ]
        );
    }

    #[test]
    fn el_texto_de_una_interaccion_exige_algo_y_tiene_tope() {
        assert_eq!(
            TextoInteraccion::nuevo("  Le escribí  ").unwrap().como_texto(),
            "Le escribí"
        );
        assert!(TextoInteraccion::nuevo("línea 1\nlínea 2\tfin").is_ok());
        assert!(TextoInteraccion::nuevo("").is_err());
        assert!(TextoInteraccion::nuevo(" \n ").is_err());
        assert!(TextoInteraccion::nuevo(&"ñ".repeat(TextoInteraccion::MAX)).is_ok());
        assert!(TextoInteraccion::nuevo(&"ñ".repeat(TextoInteraccion::MAX + 1)).is_err());
        assert_eq!(TextoInteraccion::nuevo("").unwrap_err().campo, "texto");
    }

    #[test]
    fn el_texto_de_una_interaccion_no_admite_el_caracter_nulo_ni_otros_de_control() {
        for malo in ["hola\u{0}", "hola\u{7}", "\u{1b}[31mrojo"] {
            assert!(TextoInteraccion::nuevo(malo).is_err(), "{malo:?}");
        }
    }
}
