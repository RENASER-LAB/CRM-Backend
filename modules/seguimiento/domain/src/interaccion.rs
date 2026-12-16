//! Las interacciones: lo que la gente del equipo (o el bot) hizo con la persona. La regla de negocio es una sola: la primera
//! interacción de una persona del equipo marca `atendido_en`; la del bot no cuenta (decisión del dueño, 018-R11).

use crate::valores::{ErrorDato, TextoInteraccion, TipoInteraccion};
use kernel::{OportunidadId, UsuarioId};

/// Quién hizo la interacción. El bot no es una persona del equipo: no tiene id y no cuenta como atención.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutorInteraccion {
    /// Una persona del equipo; `None` si es admin-plataforma sin cuenta enlazada en la empresa.
    Equipo(Option<UsuarioId>),
    /// El asistente de IA. Lo registra Chats por `seguimiento-api`, no una ruta HTTP.
    Bot,
}

impl AutorInteraccion {
    /// ¿Esta interacción cuenta como el primer contacto? Solo la de una persona del equipo.
    pub const fn marca_atencion(self) -> bool {
        matches!(self, Self::Equipo(_))
    }

    /// El texto estable que se guarda en la base (`autor_tipo`).
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Equipo(_) => "equipo",
            Self::Bot => "bot",
        }
    }

    /// La persona, si es del equipo y se sabe cuál. La usa el adaptador para llenar `autor_id`.
    pub const fn persona(self) -> Option<UsuarioId> {
        match self {
            Self::Equipo(p) => p,
            Self::Bot => None,
        }
    }
}

/// Una interacción por guardar, ya validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaInteraccion {
    pub oportunidad: OportunidadId,
    pub autor: AutorInteraccion,
    pub tipo: TipoInteraccion,
    pub texto: TextoInteraccion,
}

impl NuevaInteraccion {
    /// Valida el tipo y el texto con sus tipos y devuelve el primer error. La arma el caso de uso de registrar una interacción
    /// (con autor `Equipo`) y el de la API del bot (con autor `Bot`).
    pub fn nueva(
        oportunidad: OportunidadId,
        autor: AutorInteraccion,
        tipo: &str,
        texto: &str,
    ) -> Result<Self, ErrorDato> {
        Ok(Self {
            oportunidad,
            autor,
            tipo: TipoInteraccion::desde_texto(tipo)?,
            texto: TextoInteraccion::nuevo(texto)?,
        })
    }

    /// ¿Debe marcar `atendido_en` (si todavía no lo tiene)? Solo si su autor es una persona del equipo
    /// ([`AutorInteraccion::marca_atencion`]) y el tipo cuenta como atención ([`TipoInteraccion::cuenta_como_atencion`]): una
    /// nota no.
    pub const fn marca_atencion(&self) -> bool {
        self.autor.marca_atencion() && self.tipo.cuenta_como_atencion()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    const OPORTUNIDAD: OportunidadId = OportunidadId::desde(Uuid::from_u128(1));

    #[test]
    fn la_de_una_persona_del_equipo_marca_la_atencion_y_la_del_bot_no() {
        // Aceptación: 018-A15
        let persona = AutorInteraccion::Equipo(Some(UsuarioId::desde(Uuid::from_u128(7))));
        let sin_cuenta = AutorInteraccion::Equipo(None);
        assert!(persona.marca_atencion());
        assert!(
            sin_cuenta.marca_atencion(),
            "admin-plataforma también es una persona del equipo"
        );
        assert!(!AutorInteraccion::Bot.marca_atencion());
        let de_bot =
            NuevaInteraccion::nueva(OPORTUNIDAD, AutorInteraccion::Bot, "nota", "Le envió fechas").unwrap();
        assert!(!de_bot.marca_atencion());
        let de_persona = NuevaInteraccion::nueva(OPORTUNIDAD, persona, "llamada", "Contestó").unwrap();
        assert!(de_persona.marca_atencion());
    }

    #[test]
    fn una_nota_de_una_persona_no_marca_la_atencion_pero_un_whatsapp_si() {
        // Aceptación: 018-A15
        let persona = AutorInteraccion::Equipo(Some(UsuarioId::desde(Uuid::from_u128(7))));
        let nota = NuevaInteraccion::nueva(OPORTUNIDAD, persona, "nota", "Pidió fechas").unwrap();
        assert!(!nota.marca_atencion());
        for tipo in ["llamada", "correo", "whatsapp"] {
            let n = NuevaInteraccion::nueva(OPORTUNIDAD, persona, tipo, "Le escribí").unwrap();
            assert!(n.marca_atencion(), "{tipo}");
        }
        let del_bot =
            NuevaInteraccion::nueva(OPORTUNIDAD, AutorInteraccion::Bot, "whatsapp", "Hola").unwrap();
        assert!(!del_bot.marca_atencion(), "el bot nunca cuenta");
    }

    #[test]
    fn el_autor_dice_su_texto_y_su_persona() {
        let id = UsuarioId::desde(Uuid::from_u128(7));
        assert_eq!(AutorInteraccion::Equipo(Some(id)).como_texto(), "equipo");
        assert_eq!(AutorInteraccion::Equipo(Some(id)).persona(), Some(id));
        assert_eq!(AutorInteraccion::Equipo(None).persona(), None);
        assert_eq!(
            (
                AutorInteraccion::Bot.como_texto(),
                AutorInteraccion::Bot.persona()
            ),
            ("bot", None)
        );
    }

    #[test]
    fn un_tipo_o_un_texto_malo_dice_el_campo() {
        // Aceptación: 018-A16
        let autor = AutorInteraccion::Equipo(None);
        assert_eq!(
            NuevaInteraccion::nueva(OPORTUNIDAD, autor, "sms", "hola")
                .unwrap_err()
                .campo,
            "tipo"
        );
        assert_eq!(
            NuevaInteraccion::nueva(OPORTUNIDAD, autor, "nota", "  ")
                .unwrap_err()
                .campo,
            "texto"
        );
        let largo = "a".repeat(TextoInteraccion::MAX + 1);
        assert_eq!(
            NuevaInteraccion::nueva(OPORTUNIDAD, autor, "nota", &largo)
                .unwrap_err()
                .campo,
            "texto"
        );
    }
}
