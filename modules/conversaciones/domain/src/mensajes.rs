//! Lo que entra y sale de un chat como dato: el mensaje nuevo del contacto, el mensaje del equipo, la plantilla y el pase.
//! Son valores ya validados: el caso de uso los arma en la frontera y el adaptador de salida los
//! guarda sin volver a decidir nada.

use crate::error::ErrorDato;
use crate::estados::{DestinoPase, TipoMensaje};
use crate::valores::{IdExterno, TextoMensaje};
use kernel::{CanalId, PlantillaId, UsuarioId};
use time::{Duration, OffsetDateTime};

/// Cuánto se tolera que la hora de un mensaje esté adelantada respecto de la del servidor (relojes distintos).
pub const ADELANTO_TOLERADO: Duration = Duration::minutes(5);

/// Un mensaje que llegó de afuera y se registra tal cual: el que escribió el contacto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MensajeNuevo {
    pub tipo: TipoMensaje,
    pub contenido: Option<TextoMensaje>,
    pub id_externo: IdExterno,
    /// Cuándo se envió, según quien lo registra; si no lo dice, la base pone la hora del servidor.
    pub enviado_en: Option<OffsetDateTime>,
}

impl MensajeNuevo {
    /// Valida un mensaje que llegó de afuera. El texto exige contenido; una imagen, un audio, un video o un documento lo
    /// llevan como pie o sin él. Una plantilla no llega de afuera (la manda el equipo). La hora no puede estar en el
    /// futuro más allá de [`ADELANTO_TOLERADO`]: la ventana de 24 h sale de ella. Lo usa la recepción de mensajes.
    pub fn nuevo(
        tipo: &str,
        contenido: Option<&str>,
        id_externo: &str,
        enviado_en: Option<OffsetDateTime>,
        ahora: OffsetDateTime,
    ) -> Result<Self, ErrorDato> {
        let tipo = TipoMensaje::desde_texto(tipo)?;
        if tipo == TipoMensaje::Plantilla {
            return Err(ErrorDato::nuevo(
                "tipo",
                "una plantilla no llega de afuera: usa texto, imagen, audio, video o documento",
            ));
        }
        let contenido = match contenido.map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => Some(TextoMensaje::nuevo(c)?),
            None if tipo == TipoMensaje::Texto => {
                return Err(ErrorDato::nuevo(
                    "contenido",
                    "un mensaje de texto necesita su contenido",
                ));
            }
            None => None,
        };
        if enviado_en.is_some_and(|e| e > ahora + ADELANTO_TOLERADO) {
            return Err(ErrorDato::nuevo(
                "enviado_en",
                "la hora del mensaje está en el futuro",
            ));
        }
        Ok(Self {
            tipo,
            contenido,
            id_externo: IdExterno::nuevo(id_externo)?,
            enviado_en,
        })
    }
}

/// Una plantilla de WhatsApp tal como la necesita el dominio para decidir si se puede mandar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plantilla {
    pub id: PlantillaId,
    pub canal: CanalId,
    pub cuerpo: String,
    /// Meta la aprobó (`estado_meta = aprobada`).
    pub aprobada: bool,
}

impl Plantilla {
    /// ¿Se puede mandar desde este número? Solo si Meta la aprobó y es de ese número.
    pub fn disponible_en(&self, canal: CanalId) -> bool {
        self.aprobada && self.canal == canal
    }
}

/// Lo que el equipo quiere decir: un texto libre (que exige la ventana de 24 h abierta) o una plantilla (que vale siempre).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Saliente {
    Texto(TextoMensaje),
    Plantilla(Plantilla),
}

/// Un mensaje del equipo listo para guardarse y entrar a la cola de salida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MensajeDelEquipo {
    pub autor: UsuarioId,
    pub tipo: TipoMensaje,
    pub contenido: String,
    pub plantilla: Option<PlantillaId>,
}

/// Un pase: el chat cambia de manos con su motivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoPase {
    pub de: Option<UsuarioId>,
    pub a: Option<UsuarioId>,
    pub destino: DestinoPase,
    pub motivo: String,
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    fn ahora() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_765_000_000).unwrap()
    }

    #[test]
    fn un_mensaje_de_texto_exige_contenido_y_una_imagen_no() {
        assert!(MensajeNuevo::nuevo("texto", Some("hola"), "wamid.1", None, ahora()).is_ok());
        for sin in [None, Some(""), Some("   ")] {
            assert_eq!(
                MensajeNuevo::nuevo("texto", sin, "wamid.1", None, ahora())
                    .unwrap_err()
                    .campo,
                "contenido"
            );
        }
        let imagen = MensajeNuevo::nuevo("imagen", None, "wamid.2", None, ahora()).unwrap();
        assert_eq!(imagen.contenido, None);
        assert!(
            MensajeNuevo::nuevo("imagen", Some("mira"), "wamid.2", None, ahora())
                .unwrap()
                .contenido
                .is_some()
        );
    }

    #[test]
    fn una_plantilla_o_un_tipo_desconocido_no_llegan_de_afuera() {
        assert_eq!(
            MensajeNuevo::nuevo("plantilla", Some("x"), "a", None, ahora())
                .unwrap_err()
                .campo,
            "tipo"
        );
        assert_eq!(
            MensajeNuevo::nuevo("sticker", Some("x"), "a", None, ahora())
                .unwrap_err()
                .campo,
            "tipo"
        );
    }

    #[test]
    fn la_hora_en_el_futuro_se_rechaza_pero_un_pequeno_adelanto_se_tolera() {
        let casi = ahora() + Duration::minutes(4);
        assert!(MensajeNuevo::nuevo("texto", Some("hola"), "a", Some(casi), ahora()).is_ok());
        let lejos = ahora() + Duration::minutes(6);
        assert_eq!(
            MensajeNuevo::nuevo("texto", Some("hola"), "a", Some(lejos), ahora())
                .unwrap_err()
                .campo,
            "enviado_en"
        );
        assert!(
            MensajeNuevo::nuevo(
                "texto",
                Some("hola"),
                "a",
                Some(ahora() - Duration::days(30)),
                ahora()
            )
            .is_ok()
        );
    }

    #[test]
    fn el_id_externo_roto_se_rechaza_con_su_campo() {
        assert_eq!(
            MensajeNuevo::nuevo("texto", Some("hola"), "con espacio", None, ahora())
                .unwrap_err()
                .campo,
            "id_externo"
        );
    }

    #[test]
    fn una_plantilla_solo_sirve_si_esta_aprobada_y_es_del_numero() {
        let canal = CanalId::desde(Uuid::from_u128(1));
        let otro = CanalId::desde(Uuid::from_u128(2));
        let p = Plantilla {
            id: PlantillaId::desde(Uuid::from_u128(9)),
            canal,
            cuerpo: "Hola".into(),
            aprobada: true,
        };
        assert!(p.disponible_en(canal));
        assert!(!p.disponible_en(otro));
        assert!(!Plantilla { aprobada: false, ..p }.disponible_en(canal));
    }
}
