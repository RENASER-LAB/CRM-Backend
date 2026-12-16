//! La conversación: un chat con un contacto en un canal y sus transiciones. Cada una es un método con intención que valida,
//! cambia la entidad y dice qué hay que guardar ([`Cambio`]); no hay setters (arquitectura §7). El dominio no conoce la hora:
//! `ahora` llega por parámetro (ARCH-05). La guarda el adaptador de salida con la versión leída, así dos cambios a la vez no
//! se pisan.

use crate::error::{ErrorChat, ErrorDato};
use crate::estados::{DestinoPase, EstadoConversacion, EstadoEntrega, MotivoCierre, Tema, TipoMensaje};
use crate::mensajes::{MensajeDelEquipo, NuevoPase, Plantilla, Saliente};
use crate::valores::{MotivoDePase, NotaDePase, ResumenDePase};
use kernel::{CanalId, ContactoId, ConversacionId, UsuarioId, Version};
use time::{Duration, OffsetDateTime};

/// Hasta cuándo el equipo escribe texto libre: 24 h después del último mensaje del contacto (regla de WhatsApp).
pub const VENTANA: Duration = Duration::hours(24);

/// El motivo fijo del pase cuando una persona devuelve el chat al bot.
pub const MOTIVO_DEVUELTO_AL_BOT: &str = "El equipo devolvió el chat al bot";

/// ¿Sigue abierta la ventana de 24 h? Solo si el contacto escribió alguna vez y no pasaron más de 24 h desde su último mensaje.
pub fn ventana_abierta(ultimo_mensaje_contacto: Option<OffsetDateTime>, ahora: OffsetDateTime) -> bool {
    ultimo_mensaje_contacto.is_some_and(|ultimo| ahora - ultimo <= VENTANA)
}

/// Qué hizo un cambio, con el nombre que lleva en la auditoría.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accion {
    Tomar,
    Pasar,
    DevolverAlBot,
    Resolver,
    PedirPase,
}

impl Accion {
    /// El verbo de la fila de auditoría (`accion`).
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Tomar => "tomar",
            Self::Pasar => "pasar",
            Self::DevolverAlBot => "devolver_al_bot",
            Self::Resolver => "resolver",
            Self::PedirPase => "pedir_pase",
        }
    }
}

/// Lo que hay que guardar tras una transición: qué acción fue y, si el chat cambió de manos, su pase. El resto (estado,
/// asesor, motivo de cierre) ya está en la [`Conversacion`] que se cambió.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cambio {
    pub accion: Accion,
    pub pase: Option<NuevoPase>,
}

/// Los datos de una conversación tal como están guardados, para reconstruirla.
#[derive(Debug, Clone)]
pub struct DatosConversacion {
    pub id: ConversacionId,
    pub contacto: ContactoId,
    pub canal: CanalId,
    pub tema: Tema,
    pub estado: EstadoConversacion,
    pub asesor: Option<UsuarioId>,
    pub motivo_cierre: Option<MotivoCierre>,
    pub ultimo_mensaje_contacto_en: Option<OffsetDateTime>,
    pub version: Version,
}

/// Un chat. Los campos son privados: solo cambia por sus métodos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversacion {
    id: ConversacionId,
    contacto: ContactoId,
    canal: CanalId,
    tema: Tema,
    estado: EstadoConversacion,
    asesor: Option<UsuarioId>,
    motivo_cierre: Option<MotivoCierre>,
    ultimo_mensaje_contacto_en: Option<OffsetDateTime>,
    version: Version,
}

impl Conversacion {
    /// Reconstruye el chat desde lo guardado. Revisa lo que la base también exige: un chat `equipo` tiene asesor, uno `bot`
    /// o `esperando` no, y solo uno `cerrada` lleva motivo de cierre. Si no se cumple, el dato guardado está roto.
    pub fn reconstruir(d: DatosConversacion) -> Result<Self, ErrorDato> {
        let coherente = match d.estado {
            EstadoConversacion::Equipo => d.asesor.is_some() && d.motivo_cierre.is_none(),
            EstadoConversacion::Bot | EstadoConversacion::Esperando => {
                d.asesor.is_none() && d.motivo_cierre.is_none()
            }
            EstadoConversacion::Cerrada => d.motivo_cierre.is_some(),
        };
        if !coherente {
            return Err(ErrorDato::nuevo(
                "estado",
                "el estado del chat no coincide con su asesor o su motivo de cierre",
            ));
        }
        Ok(Self {
            id: d.id,
            contacto: d.contacto,
            canal: d.canal,
            tema: d.tema,
            estado: d.estado,
            asesor: d.asesor,
            motivo_cierre: d.motivo_cierre,
            ultimo_mensaje_contacto_en: d.ultimo_mensaje_contacto_en,
            version: d.version,
        })
    }

    pub const fn id(&self) -> ConversacionId {
        self.id
    }
    pub const fn contacto(&self) -> ContactoId {
        self.contacto
    }
    pub const fn canal(&self) -> CanalId {
        self.canal
    }
    pub const fn tema(&self) -> Tema {
        self.tema
    }
    pub const fn estado(&self) -> EstadoConversacion {
        self.estado
    }
    /// Quién lo tiene (o lo tuvo, si está resuelto).
    pub const fn asesor(&self) -> Option<UsuarioId> {
        self.asesor
    }
    pub const fn motivo_cierre(&self) -> Option<MotivoCierre> {
        self.motivo_cierre
    }
    pub const fn ultimo_mensaje_contacto_en(&self) -> Option<OffsetDateTime> {
        self.ultimo_mensaje_contacto_en
    }
    /// La versión con que se leyó: el adaptador la exige al guardar.
    pub const fn version(&self) -> Version {
        self.version
    }

    /// ¿Lo tiene esta persona ahora? Es el «esMio» del frontend: está con el equipo y es su asesor.
    pub fn es_de(&self, persona: UsuarioId) -> bool {
        self.estado == EstadoConversacion::Equipo && self.asesor == Some(persona)
    }

    /// Falla con [`ErrorChat::NoEsSuyo`] si el chat no lo tiene esta persona: base de pasar, devolver, resolver y responder.
    fn exigir_de(&self, persona: UsuarioId) -> Result<(), ErrorChat> {
        if self.es_de(persona) {
            Ok(())
        } else {
            Err(ErrorChat::NoEsSuyo)
        }
    }

    /// Tomar: el chat no está resuelto ni lo tiene otra persona, y el número no tiene otro responsable (cada número es
    /// exclusivo de su responsable para que nadie responda con datos de otra cuenta). Pasa a `equipo` con esta persona.
    /// `responsable` es el del número del chat, si lo tiene.
    pub fn tomar(&mut self, persona: UsuarioId, responsable: Option<UsuarioId>) -> Result<Cambio, ErrorChat> {
        if self.estado == EstadoConversacion::Cerrada {
            return Err(ErrorChat::Cerrada);
        }
        if self.asesor.is_some() {
            return Err(ErrorChat::YaTomado);
        }
        if responsable.is_some_and(|r| r != persona) {
            return Err(ErrorChat::NoEsElResponsable);
        }
        self.estado = EstadoConversacion::Equipo;
        self.asesor = Some(persona);
        Ok(Cambio {
            accion: Accion::Tomar,
            pase: None,
        })
    }

    /// Responder: solo quien tiene el chat. El texto libre exige la ventana de 24 h abierta ([`ventana_abierta`]); una
    /// plantilla vale siempre, pero tiene que estar aprobada y ser del número del chat. Devuelve el mensaje listo para
    /// guardarse; el chat no cambia de estado.
    pub fn responder(
        &self,
        persona: UsuarioId,
        saliente: Saliente,
        ahora: OffsetDateTime,
    ) -> Result<MensajeDelEquipo, ErrorChat> {
        self.exigir_de(persona)?;
        match saliente {
            Saliente::Texto(texto) => {
                if !ventana_abierta(self.ultimo_mensaje_contacto_en, ahora) {
                    return Err(ErrorChat::VentanaCerrada);
                }
                Ok(MensajeDelEquipo {
                    autor: persona,
                    tipo: TipoMensaje::Texto,
                    contenido: texto.como_texto().to_owned(),
                    plantilla: None,
                })
            }
            Saliente::Plantilla(p) => {
                if !p.disponible_en(self.canal) {
                    return Err(ErrorChat::PlantillaNoDisponible);
                }
                Ok(MensajeDelEquipo {
                    autor: persona,
                    tipo: TipoMensaje::Plantilla,
                    contenido: p.cuerpo,
                    plantilla: Some(p.id),
                })
            }
        }
    }

    /// Reenviar un mensaje que quedó `fallido`: solo quien tiene el chat, y solo si de verdad está fallido. Un texto exige la
    /// ventana de 24 h abierta, como al responder; una plantilla vale siempre, pero tiene que SEGUIR aprobada y ser del número del
    /// chat (`plantilla`, tal como está hoy: pudo editarse o rechazarse desde que se mandó). No cambia el chat: el adaptador
    /// vuelve a poner el mensaje en la cola de salida.
    pub fn reenviar(
        &self,
        persona: UsuarioId,
        tipo: TipoMensaje,
        entrega: Option<EstadoEntrega>,
        plantilla: Option<&Plantilla>,
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorChat> {
        self.exigir_de(persona)?;
        if entrega != Some(EstadoEntrega::Fallido) {
            return Err(ErrorChat::NoEstaFallido);
        }
        if tipo == TipoMensaje::Texto && !ventana_abierta(self.ultimo_mensaje_contacto_en, ahora) {
            return Err(ErrorChat::VentanaCerrada);
        }
        if tipo == TipoMensaje::Plantilla && !plantilla.is_some_and(|p| p.disponible_en(self.canal)) {
            return Err(ErrorChat::PlantillaNoDisponible);
        }
        Ok(())
    }

    /// Pasar a otra persona del equipo: solo quien lo tiene, nunca a sí mismo y con una nota de por qué. Sigue en `equipo`,
    /// ahora con `a` como asesor. Que `a` sea del equipo con permiso de atender lo comprueba el caso de uso.
    pub fn pasar(&mut self, persona: UsuarioId, a: UsuarioId, nota: NotaDePase) -> Result<Cambio, ErrorChat> {
        self.exigir_de(persona)?;
        if a == persona {
            return Err(ErrorChat::ASiMismo);
        }
        self.asesor = Some(a);
        Ok(Cambio {
            accion: Accion::Pasar,
            pase: Some(NuevoPase {
                de: Some(persona),
                a: Some(a),
                destino: DestinoPase::Persona,
                motivo: nota.como_texto().to_owned(),
                resumen: None,
            }),
        })
    }

    /// Devolver al bot: solo quien lo tiene. El bot vuelve a responder y el chat queda libre (`bot`, sin asesor).
    pub fn devolver_al_bot(&mut self, persona: UsuarioId) -> Result<Cambio, ErrorChat> {
        self.exigir_de(persona)?;
        self.estado = EstadoConversacion::Bot;
        self.asesor = None;
        Ok(Cambio {
            accion: Accion::DevolverAlBot,
            pase: Some(NuevoPase {
                de: Some(persona),
                a: None,
                destino: DestinoPase::Bot,
                motivo: MOTIVO_DEVUELTO_AL_BOT.to_owned(),
                resumen: None,
            }),
        })
    }

    /// Resolver: solo quien lo tiene y con su motivo (alimenta los reportes). Pasa a `cerrada`; el asesor queda anotado.
    pub fn resolver(&mut self, persona: UsuarioId, motivo: MotivoCierre) -> Result<Cambio, ErrorChat> {
        self.exigir_de(persona)?;
        self.estado = EstadoConversacion::Cerrada;
        self.motivo_cierre = Some(motivo);
        Ok(Cambio {
            accion: Accion::Resolver,
            pase: None,
        })
    }

    /// Pedir el pase a una persona: lo hace el bot y solo desde `bot`. Pasa a `esperando`, con su motivo y su resumen.
    pub fn pedir_pase(
        &mut self,
        motivo: MotivoDePase,
        resumen: Option<ResumenDePase>,
    ) -> Result<Cambio, ErrorChat> {
        if self.estado != EstadoConversacion::Bot {
            return Err(ErrorChat::EstadoInvalido);
        }
        self.estado = EstadoConversacion::Esperando;
        Ok(Cambio {
            accion: Accion::PedirPase,
            pase: Some(NuevoPase::a_la_cola(motivo, resumen)),
        })
    }
}
