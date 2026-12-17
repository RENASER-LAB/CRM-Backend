//! Valores pequeños del módulo: ids, proveedor, método de conexión, estado de la conexión, tarea y orden de la ruta. Cada
//! enumeración sabe su texto en la base (`como_texto` / `desde_texto`) y es la misma lista que los CHECK de la migración.

use uuid::Uuid;

/// Declara un id con tipo propio sobre un `Uuid`, para que el compilador no deje confundir una conexión con un trabajo.
macro_rules! id {
    ($nombre:ident, $que:literal) => {
        #[doc = concat!("Id de ", $que, ". Lo genera la base con `uuidv7()`.")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $nombre(Uuid);

        impl $nombre {
            /// Envuelve un `Uuid` que ya existe (de la base).
            pub const fn desde(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// Devuelve el `Uuid` de adentro.
            pub const fn valor(self) -> Uuid {
                self.0
            }
        }
    };
}

id!(ConexionId, "una conexión de IA");
id!(TrabajoId, "un trabajo de la cola de IA");
id!(DocumentoId, "un documento de la biblioteca de IA");

/// Declara una enumeración cerrada con su texto de la base en los dos sentidos.
macro_rules! texto_cerrado {
    ($(#[$meta:meta])* $nombre:ident { $($(#[$vmeta:meta])* $variante:ident => $texto:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $nombre {
            $($(#[$vmeta])* $variante),+
        }

        impl $nombre {
            /// El texto que se guarda en la base.
            pub const fn como_texto(self) -> &'static str {
                match self { $(Self::$variante => $texto),+ }
            }

            /// Lee el texto de la base; `None` si no es uno de los valores del CHECK.
            pub fn desde_texto(texto: &str) -> Option<Self> {
                match texto { $($texto => Some(Self::$variante),)+ _ => None }
            }
        }
    };
}

texto_cerrado! {
    /// Quién presta el modelo.
    Proveedor {
        Openai => "openai",
        Deepseek => "deepseek",
    }
}

texto_cerrado! {
    /// Cómo se entra al proveedor: con la suscripción de ChatGPT (`siwc`, `codex`) o con una clave de API.
    Metodo {
        /// «Sign in with ChatGPT»: la suscripción, sin costo por uso.
        Siwc => "siwc",
        /// Sesión de Codex de la suscripción, sin costo por uso.
        Codex => "codex",
        /// Clave de API: se paga por uso.
        ClaveApi => "clave_api",
    }
}

impl Metodo {
    /// ¿Cada llamada cuesta dinero? Solo con la clave de API; con la suscripción el costo va vacío.
    pub const fn cobra_por_uso(self) -> bool {
        matches!(self, Self::ClaveApi)
    }
}

texto_cerrado! {
    /// En qué punto está una conexión.
    EstadoConexion {
        /// Creada pero todavía sin cuenta o llave: no se usa.
        PorVincular => "por_vincular",
        /// Lista para usarse.
        Activa => "activa",
        /// Se acabó el cupo del plan; vuelve en `cupo_vuelve_en`.
        SinCupo => "sin_cupo",
        /// La sesión venció: la reconecta una persona.
        Vencida => "vencida",
        /// Se retiró a propósito: no vuelve.
        Revocada => "revocada",
    }
}

texto_cerrado! {
    /// Para qué se usa la IA. `Chatbot` y `Embeddings` existen en las rutas aunque el agente de publicaciones no los use.
    TareaIa {
        Texto => "texto",
        Imagen => "imagen",
        Analisis => "analisis",
        Chatbot => "chatbot",
        Embeddings => "embeddings",
    }
}

impl TareaIa {
    /// ¿Puede ir a la cola de trabajos largos? Solo las tres que usa el contenido (el CHECK de `ia_trabajos`).
    pub const fn es_de_cola(self) -> bool {
        matches!(self, Self::Texto | Self::Imagen | Self::Analisis)
    }
}

/// Qué lugar ocupa una ruta: principal (1) o respaldo (2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Orden {
    Principal,
    Respaldo,
}

impl Orden {
    /// El número que se guarda en la base.
    pub const fn numero(self) -> i16 {
        match self {
            Self::Principal => 1,
            Self::Respaldo => 2,
        }
    }

    /// Lee el número de la base; `None` si no es 1 ni 2.
    pub const fn desde_numero(numero: i16) -> Option<Self> {
        match numero {
            1 => Some(Self::Principal),
            2 => Some(Self::Respaldo),
            _ => None,
        }
    }
}

texto_cerrado! {
    /// En qué punto está un documento de la biblioteca (spec 025). Solo los `listo` salen en una búsqueda.
    EstadoDocumento {
        /// Recién subido o reactivado: le faltan vectores.
        Procesando => "procesando",
        /// Todos sus fragmentos tienen vector: se puede entregar.
        Listo => "listo",
        /// Se agotaron los reintentos de los vectores; una persona lo puede reintentar.
        Fallido => "fallido",
        /// Retirado a propósito: sale de toda búsqueda y se puede reactivar (Q10).
        Archivado => "archivado",
    }
}

texto_cerrado! {
    /// Por qué no se pudieron calcular los vectores de un documento. Nunca lleva el texto del proveedor.
    MotivoFalloDocumento {
        SinRuta => "sin_ruta",
        SinCupo => "sin_cupo",
        SesionVencida => "sesion_vencida",
        Tiempo => "tiempo",
        Proveedor => "proveedor",
        Otro => "otro",
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_texto_va_y_vuelve_y_uno_desconocido_no_existe() {
        for e in [
            EstadoConexion::PorVincular,
            EstadoConexion::Activa,
            EstadoConexion::SinCupo,
            EstadoConexion::Vencida,
            EstadoConexion::Revocada,
        ] {
            assert_eq!(EstadoConexion::desde_texto(e.como_texto()), Some(e));
        }
        for t in [
            TareaIa::Texto,
            TareaIa::Imagen,
            TareaIa::Analisis,
            TareaIa::Chatbot,
            TareaIa::Embeddings,
        ] {
            assert_eq!(TareaIa::desde_texto(t.como_texto()), Some(t));
        }
        assert_eq!(Metodo::desde_texto("clave_api"), Some(Metodo::ClaveApi));
        assert_eq!(Proveedor::desde_texto("openai"), Some(Proveedor::Openai));
        assert_eq!(EstadoConexion::desde_texto("apagada"), None);
        assert_eq!(Metodo::desde_texto("CLAVE_API"), None);
    }

    #[test]
    fn el_orden_solo_acepta_principal_y_respaldo() {
        assert_eq!(Orden::desde_numero(1), Some(Orden::Principal));
        assert_eq!(Orden::desde_numero(2), Some(Orden::Respaldo));
        assert_eq!(Orden::desde_numero(0), None);
        assert_eq!(Orden::desde_numero(3), None);
        assert_eq!(Orden::Respaldo.numero(), 2);
    }

    #[test]
    fn solo_la_clave_de_api_cobra_por_uso_y_solo_tres_tareas_van_a_la_cola() {
        assert!(Metodo::ClaveApi.cobra_por_uso());
        assert!(!Metodo::Siwc.cobra_por_uso());
        assert!(!Metodo::Codex.cobra_por_uso());
        assert!(TareaIa::Imagen.es_de_cola());
        assert!(!TareaIa::Chatbot.es_de_cola());
        assert!(!TareaIa::Embeddings.es_de_cola());
    }
}
