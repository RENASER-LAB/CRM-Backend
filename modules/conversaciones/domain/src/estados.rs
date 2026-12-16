//! Las listas cerradas del módulo de chats (estado, tema, motivo de cierre, temperatura, tipo de mensaje, entrega…). Cada
//! una sale de su texto de la base y vuelve a él; un texto fuera de la lista es un dato inválido, nunca un valor a medias.

use crate::error::ErrorDato;

/// Declara una lista cerrada con su texto (el de la base y el de la API), `codigo`, `desde_texto` y `TODOS`. `$campo` es el
/// campo que se nombra si el texto no es de la lista.
macro_rules! lista_cerrada {
    ($(#[$meta:meta])* $nombre:ident, $campo:literal, { $($(#[$vm:meta])* $variante:ident => $codigo:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $nombre {
            $($(#[$vm])* $variante,)+
        }

        impl $nombre {
            /// Todos los valores, en el orden en que se declaran.
            pub const TODOS: &'static [Self] = &[$(Self::$variante),+];

            /// El texto estable que se guarda y viaja por la API.
            pub const fn codigo(self) -> &'static str {
                match self {
                    $(Self::$variante => $codigo,)+
                }
            }

            /// Lee el valor desde su texto; uno que no es de la lista es un dato inválido del campo.
            pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
                Self::TODOS.iter().copied().find(|v| v.codigo() == texto).ok_or_else(|| {
                    let validos: Vec<&str> = Self::TODOS.iter().map(|v| v.codigo()).collect();
                    ErrorDato::nuevo($campo, format!("usa uno de: {}", validos.join(", ")))
                })
            }
        }
    };
}

lista_cerrada! {
    /// En qué parte del ciclo está un chat.
    EstadoConversacion, "estado", {
        /// Lo atiende el bot.
        Bot => "bot",
        /// Espera a una persona del equipo.
        Esperando => "esperando",
        /// Lo tiene una persona del equipo.
        Equipo => "equipo",
        /// Resuelto.
        Cerrada => "cerrada",
    }
}

impl EstadoConversacion {
    /// El puesto en el orden de la bandeja: primero los que esperan, luego el bot, el equipo y los resueltos.
    pub const fn rango(self) -> u8 {
        match self {
            Self::Esperando => 0,
            Self::Bot => 1,
            Self::Equipo => 2,
            Self::Cerrada => 3,
        }
    }
}

lista_cerrada! {
    /// De qué trata el chat. Contratación de personal la atiende el equipo directamente: el bot no responde.
    Tema, "tema", {
        Cliente => "cliente",
        Contratacion => "contratacion",
    }
}

impl Tema {
    /// El estado con que nace un chat de este tema: el de contratación espera a una persona; los demás, al bot.
    pub const fn estado_inicial(self) -> EstadoConversacion {
        match self {
            Self::Cliente => EstadoConversacion::Bot,
            Self::Contratacion => EstadoConversacion::Esperando,
        }
    }
}

lista_cerrada! {
    /// Por qué se resolvió un chat; alimenta los reportes.
    MotivoCierre, "motivo", {
        Inscrito => "inscrito",
        NoInteresa => "no_interesa",
        NoResponde => "no_responde",
        Bot => "bot",
    }
}

lista_cerrada! {
    /// Las cuatro secciones de la bandeja (como `seccionDe` del frontend).
    Seccion, "seccion", {
        Espera => "espera",
        Atendiendo => "atendiendo",
        Bot => "bot",
        Resuelto => "resuelto",
    }
}

impl Seccion {
    /// El estado de los chats de esta sección.
    pub const fn estado(self) -> EstadoConversacion {
        match self {
            Self::Espera => EstadoConversacion::Esperando,
            Self::Atendiendo => EstadoConversacion::Equipo,
            Self::Bot => EstadoConversacion::Bot,
            Self::Resuelto => EstadoConversacion::Cerrada,
        }
    }
}

lista_cerrada! {
    /// Qué tan cerca está de comprar, según la IA.
    Temperatura, "temperatura", {
        Caliente => "caliente",
        Tibio => "tibio",
        Frio => "frio",
    }
}

lista_cerrada! {
    /// Quién escribió el mensaje.
    AutorMensaje, "autor", {
        Contacto => "contacto",
        Equipo => "equipo",
        /// El bot o la IA.
        Ia => "ia",
        Sistema => "sistema",
    }
}

lista_cerrada! {
    /// Qué clase de mensaje es.
    TipoMensaje, "tipo", {
        Texto => "texto",
        Imagen => "imagen",
        Audio => "audio",
        Video => "video",
        Documento => "documento",
        Plantilla => "plantilla",
    }
}

lista_cerrada! {
    /// Adónde pasa el chat en un pase.
    DestinoPase, "destino", {
        /// A una persona del equipo.
        Persona => "persona",
        /// A la cola de espera.
        Cola => "cola",
        /// De vuelta al bot.
        Bot => "bot",
    }
}

lista_cerrada! {
    /// La categoría de una plantilla de WhatsApp.
    CategoriaDePlantilla, "categoria", {
        Utilidad => "utilidad",
        Marketing => "marketing",
        Autenticacion => "autenticacion",
    }
}

lista_cerrada! {
    /// Las redes que el Administrador da de alta como canal (spec 026). WhatsApp no está: sus números se dan de alta por las líneas.
    RedSocial, "plataforma", {
        Facebook => "facebook",
        Instagram => "instagram",
        Tiktok => "tiktok",
    }
}

lista_cerrada! {
    /// Si un canal está en uso. Los canales no se borran: se desconectan (arquitectura §7).
    EstadoDeCanal, "estado", {
        Conectado => "conectado",
        Desconectado => "desconectado",
    }
}

lista_cerrada! {
    /// Lo que Meta dijo de una plantilla.
    EstadoMeta, "estado_meta", {
        Pendiente => "pendiente",
        Aprobada => "aprobada",
        Rechazada => "rechazada",
    }
}

lista_cerrada! {
    /// Cómo va un mensaje del equipo según quien lo envía.
    EstadoEntrega, "estado", {
        Enviado => "enviado",
        Entregado => "entregado",
        Leido => "leido",
        Fallido => "fallido",
    }
}

impl EstadoEntrega {
    /// ¿Puede un mensaje que está en `actual` (o sin confirmar todavía) pasar a `self`? Solo hacia adelante: `enviado` →
    /// `entregado` → `leido`; `fallido` solo antes de entregarse. Una confirmación atrasada o repetida no pasa y no es un
    /// error: quien confirma recibe el estado en que quedó.
    pub const fn puede_venir_de(self, actual: Option<Self>) -> bool {
        matches!(
            (actual, self),
            (None, _)
                | (Some(Self::Enviado), Self::Entregado | Self::Leido | Self::Fallido)
                | (Some(Self::Entregado), Self::Leido)
        )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_lista_lee_su_texto_y_rechaza_lo_demas() {
        for e in EstadoConversacion::TODOS {
            assert_eq!(EstadoConversacion::desde_texto(e.codigo()), Ok(*e));
        }
        for malo in ["", "BOT", "bot ", "cerrado", "resuelto"] {
            let e = EstadoConversacion::desde_texto(malo).unwrap_err();
            assert_eq!(e.campo, "estado", "{malo}");
        }
        assert_eq!(
            MotivoCierre::desde_texto("no_interesa"),
            Ok(MotivoCierre::NoInteresa)
        );
        assert_eq!(
            MotivoCierre::desde_texto("no-interesa").unwrap_err().campo,
            "motivo"
        );
        assert!(Temperatura::desde_texto("hirviendo").is_err());
    }

    #[test]
    fn el_orden_de_la_bandeja_es_esperando_bot_equipo_cerrada() {
        let mut estados = EstadoConversacion::TODOS.to_vec();
        estados.sort_by_key(|e| e.rango());
        assert_eq!(
            estados,
            [
                EstadoConversacion::Esperando,
                EstadoConversacion::Bot,
                EstadoConversacion::Equipo,
                EstadoConversacion::Cerrada
            ]
        );
    }

    #[test]
    fn cada_seccion_apunta_a_su_estado_y_el_tema_de_contratacion_espera_a_una_persona() {
        assert_eq!(Seccion::Espera.estado(), EstadoConversacion::Esperando);
        assert_eq!(Seccion::Atendiendo.estado(), EstadoConversacion::Equipo);
        assert_eq!(Seccion::Bot.estado(), EstadoConversacion::Bot);
        assert_eq!(Seccion::Resuelto.estado(), EstadoConversacion::Cerrada);
        assert_eq!(Tema::Cliente.estado_inicial(), EstadoConversacion::Bot);
        assert_eq!(Tema::Contratacion.estado_inicial(), EstadoConversacion::Esperando);
    }

    #[test]
    fn la_entrega_solo_avanza() {
        use EstadoEntrega::*;
        assert!(Enviado.puede_venir_de(None));
        assert!(Fallido.puede_venir_de(None));
        assert!(Entregado.puede_venir_de(Some(Enviado)));
        assert!(Leido.puede_venir_de(Some(Enviado)));
        assert!(Leido.puede_venir_de(Some(Entregado)));
        assert!(Fallido.puede_venir_de(Some(Enviado)));
        // Atrasadas, repetidas o imposibles: no pasan.
        assert!(!Entregado.puede_venir_de(Some(Leido)));
        assert!(!Enviado.puede_venir_de(Some(Enviado)));
        assert!(!Enviado.puede_venir_de(Some(Entregado)));
        assert!(!Fallido.puede_venir_de(Some(Entregado)));
        assert!(!Fallido.puede_venir_de(Some(Leido)));
        assert!(!Leido.puede_venir_de(Some(Fallido)));
        assert!(!Enviado.puede_venir_de(Some(Fallido)));
    }
}
