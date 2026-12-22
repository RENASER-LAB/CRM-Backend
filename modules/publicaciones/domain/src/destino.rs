//! Un destino es dónde sale una publicación: un canal y una ubicación (feed, historia o reel). Aquí viven su máquina de estados,
//! copiada de n8n (023-R14, P8-A), qué ubicación vale en cada red (P10-A) y la política de reintentos (P7-A). Cada transición es
//! un método con nombre de intención; cualquier otra es [`ErrorPublicacion::TransicionDeDestino`]. Sin hora ni ids (ARCH-05):
//! las horas las pone quien llama.

use crate::error::ErrorPublicacion;
use crate::red::Plataforma;
use time::Duration;

/// Dónde aparece en la red (`publicacion_destinos.ubicacion`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Ubicacion {
    Feed,
    Historia,
    Reel,
}

impl Ubicacion {
    /// Texto tal como se guarda.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Feed => "feed",
            Self::Historia => "historia",
            Self::Reel => "reel",
        }
    }

    /// Lee la ubicación desde su texto; otra es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorPublicacion> {
        match texto {
            "feed" => Ok(Self::Feed),
            "historia" => Ok(Self::Historia),
            "reel" => Ok(Self::Reel),
            _ => Err(ErrorPublicacion::dato("ubicacion", "usa feed, historia o reel")),
        }
    }

    /// Las ubicaciones que valen en esa red, en el orden en que se ofrecen (ver [`Self::vale_en`]).
    pub fn de_red(red: Plataforma) -> Vec<Self> {
        [Self::Feed, Self::Historia, Self::Reel]
            .into_iter()
            .filter(|u| u.vale_en(red))
            .collect()
    }

    /// Si la ubicación vale en esa red en esta fase (P10-A): Instagram y Facebook, feed e historia; TikTok, solo fotos en el feed.
    /// El reel queda para la spec de videos: el agente no produce videos.
    pub fn vale_en(self, red: Plataforma) -> bool {
        match red {
            Plataforma::Instagram | Plataforma::Facebook => matches!(self, Self::Feed | Self::Historia),
            Plataforma::Tiktok => self == Self::Feed,
        }
    }
}

/// Estado de un destino (`publicacion_destinos.estado`, ampliado en P8-A).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDestino {
    /// Espera su hora.
    Programada,
    /// Lo tomó el trabajador y está saliendo (con arriendo).
    Publicando,
    /// Volverá a intentarse a su hora (`siguiente_intento_en`).
    Reintento,
    /// No se sabe si salió: se verifica antes de reintentar (no se reenvía a ciegas, 023-R12).
    SinConfirmar,
    Publicada,
    Fallida,
    Cancelada,
}

/// Lo que pasó al entregar un destino a la red. Es lo que el caso de uso sabe tras llamar al puerto de la red.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entrega {
    /// La red la publicó.
    Publicada,
    /// La red la rechazó antes de publicar: seguro de reintentar a mano.
    Rechazada,
    /// No se sabe si salió (se cortó a mitad, o tardó de más).
    Incierta,
    /// La red pide esperar (límite de la red); no cuenta como intento.
    Limite,
}

impl EstadoDestino {
    /// Texto tal como se guarda.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Programada => "programada",
            Self::Publicando => "publicando",
            Self::Reintento => "reintento",
            Self::SinConfirmar => "sin_confirmar",
            Self::Publicada => "publicada",
            Self::Fallida => "fallida",
            Self::Cancelada => "cancelada",
        }
    }

    /// Lee el estado desde su texto; uno desconocido es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorPublicacion> {
        [
            Self::Programada,
            Self::Publicando,
            Self::Reintento,
            Self::SinConfirmar,
            Self::Publicada,
            Self::Fallida,
            Self::Cancelada,
        ]
        .into_iter()
        .find(|e| e.como_texto() == texto)
        .ok_or_else(|| ErrorPublicacion::dato("estado", "estado de destino desconocido"))
    }

    /// El error de una transición que no existe.
    fn no_puede(self, hacia: Self) -> ErrorPublicacion {
        ErrorPublicacion::TransicionDeDestino {
            desde: self.como_texto(),
            hacia: hacia.como_texto(),
        }
    }

    /// Lo toma el trabajador: `Programada | Reintento → Publicando`.
    pub fn reclamar(self) -> Result<Self, ErrorPublicacion> {
        match self {
            Self::Programada | Self::Reintento => Ok(Self::Publicando),
            otro => Err(otro.no_puede(Self::Publicando)),
        }
    }

    /// El resultado de entregar a la red: publicada, fallida (rechazo claro), sin confirmar (incierta) o reintento (límite).
    /// Solo desde `Publicando`.
    pub fn tras_entrega(self, entrega: Entrega) -> Result<Self, ErrorPublicacion> {
        let hacia = match entrega {
            Entrega::Publicada => Self::Publicada,
            Entrega::Rechazada => Self::Fallida,
            Entrega::Incierta => Self::SinConfirmar,
            Entrega::Limite => Self::Reintento,
        };
        match self {
            Self::Publicando => Ok(hacia),
            otro => Err(otro.no_puede(hacia)),
        }
    }

    /// El arriendo venció a mitad (el servicio cayó): `Publicando → SinConfirmar`, nunca se reenvía a ciegas.
    pub fn quedar_sin_confirmar(self) -> Result<Self, ErrorPublicacion> {
        match self {
            Self::Publicando => Ok(Self::SinConfirmar),
            otro => Err(otro.no_puede(Self::SinConfirmar)),
        }
    }

    /// Tras verificar lo incierto en la red: si apareció, publicada; si no, reintento mientras quede algún intento de la
    /// `politica` (los `intentos` ya hechos) y fallida al pasar el tope. Solo desde `SinConfirmar`.
    pub fn verificada(
        self,
        encontrada: bool,
        intentos: u16,
        politica: &PoliticaDeReintento,
    ) -> Result<Self, ErrorPublicacion> {
        let hacia = if encontrada {
            Self::Publicada
        } else if intentos < politica.max_intentos() {
            Self::Reintento
        } else {
            Self::Fallida
        };
        match self {
            Self::SinConfirmar => Ok(hacia),
            otro => Err(otro.no_puede(hacia)),
        }
    }

    /// Una persona con permiso cancela lo que aún no salió (o lo cancela la devolución): `Programada | Reintento → Cancelada`.
    pub fn cancelar(self) -> Result<Self, ErrorPublicacion> {
        match self {
            Self::Programada | Self::Reintento => Ok(Self::Cancelada),
            otro => Err(otro.no_puede(Self::Cancelada)),
        }
    }

    /// Una persona con permiso reintenta una salida fallida, sin pedir aprobación otra vez (`estado-espacio.ts:116-126`):
    /// `Fallida → Programada`.
    pub fn reintentar_a_mano(self) -> Result<Self, ErrorPublicacion> {
        match self {
            Self::Fallida => Ok(Self::Programada),
            otro => Err(otro.no_puede(Self::Programada)),
        }
    }

    /// Fijar otra vez un destino antes de que salga (cambiar la hora, o volver a agregar uno cancelado):
    /// `Programada | Cancelada → Programada`.
    pub fn reprogramar(self) -> Result<Self, ErrorPublicacion> {
        match self {
            Self::Programada | Self::Cancelada => Ok(Self::Programada),
            otro => Err(otro.no_puede(Self::Programada)),
        }
    }

    /// Si ya no cambiará: publicada o cancelada (fallida admite el reintento manual).
    pub fn es_final(self) -> bool {
        matches!(self, Self::Publicada | Self::Cancelada)
    }
}

/// Cuántos intentos hay y cuánto se espera para verificar lo incierto (P7-A, como n8n: 3 intentos y 5 minutos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoliticaDeReintento {
    max_intentos: u16,
    espera_para_verificar: Duration,
}

impl PoliticaDeReintento {
    /// Intentos en total, contando el primero (n8n, `build_workflows.py:7895`).
    pub const MAX_INTENTOS: u16 = 3;
    /// Cuánto se espera antes de mirar en la red si lo incierto salió (n8n: lo `UNKNOWN` de más de 5 minutos).
    pub const ESPERA_PARA_VERIFICAR: Duration = Duration::minutes(5);

    /// La política con sus valores: al menos un intento y una espera no negativa.
    pub fn nueva(max_intentos: u16, espera_para_verificar: Duration) -> Result<Self, ErrorPublicacion> {
        if max_intentos == 0 {
            return Err(ErrorPublicacion::dato("max_intentos", "debe ser al menos 1"));
        }
        if espera_para_verificar.is_negative() {
            return Err(ErrorPublicacion::dato(
                "espera_para_verificar",
                "no puede ser negativa",
            ));
        }
        Ok(Self {
            max_intentos,
            espera_para_verificar,
        })
    }

    /// La de n8n: [`Self::MAX_INTENTOS`] y [`Self::ESPERA_PARA_VERIFICAR`].
    pub const fn de_n8n() -> Self {
        Self {
            max_intentos: Self::MAX_INTENTOS,
            espera_para_verificar: Self::ESPERA_PARA_VERIFICAR,
        }
    }

    /// Da el tope de entregas que usa el publicador al verificar.
    pub fn max_intentos(&self) -> u16 {
        self.max_intentos
    }
    /// Da la espera antes de buscar en la red una entrega incierta.
    pub fn espera_para_verificar(&self) -> Duration {
        self.espera_para_verificar
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use EstadoDestino::*;

    const TODOS: [EstadoDestino; 7] = [
        Programada,
        Publicando,
        Reintento,
        SinConfirmar,
        Publicada,
        Fallida,
        Cancelada,
    ];

    #[test]
    fn el_estado_va_y_vuelve_como_texto() {
        for e in TODOS {
            assert_eq!(EstadoDestino::desde_texto(e.como_texto()).unwrap(), e);
        }
        assert!(EstadoDestino::desde_texto("enviada").is_err());
    }

    /// Los estados desde los que `f` sí mueve, comprobando de paso que desde los demás falla con su error.
    fn validos(f: impl Fn(EstadoDestino) -> Result<EstadoDestino, ErrorPublicacion>) -> Vec<EstadoDestino> {
        TODOS
            .into_iter()
            .filter(|e| match f(*e) {
                Ok(_) => true,
                Err(ErrorPublicacion::TransicionDeDestino { .. }) => false,
                Err(otro) => panic!("error inesperado {otro:?}"),
            })
            .collect()
    }

    // Aceptación: 023-R14
    #[test]
    fn cada_transicion_solo_existe_desde_sus_estados() {
        assert_eq!(validos(EstadoDestino::reclamar), vec![Programada, Reintento]);
        assert_eq!(validos(|e| e.tras_entrega(Entrega::Publicada)), vec![Publicando]);
        assert_eq!(validos(EstadoDestino::quedar_sin_confirmar), vec![Publicando]);
        let p = PoliticaDeReintento::de_n8n();
        assert_eq!(validos(|e| e.verificada(true, 1, &p)), vec![SinConfirmar]);
        assert_eq!(validos(EstadoDestino::cancelar), vec![Programada, Reintento]);
        assert_eq!(validos(EstadoDestino::reintentar_a_mano), vec![Fallida]);
        assert_eq!(validos(EstadoDestino::reprogramar), vec![Programada, Cancelada]);
    }

    #[test]
    fn la_entrega_decide_el_estado_que_sigue() {
        assert_eq!(Publicando.tras_entrega(Entrega::Publicada).unwrap(), Publicada);
        assert_eq!(Publicando.tras_entrega(Entrega::Rechazada).unwrap(), Fallida);
        assert_eq!(Publicando.tras_entrega(Entrega::Incierta).unwrap(), SinConfirmar);
        assert_eq!(Publicando.tras_entrega(Entrega::Limite).unwrap(), Reintento);
    }

    // Aceptación: 023-R16
    #[test]
    fn lo_incierto_se_verifica_y_al_pasar_el_tope_falla() {
        let p = PoliticaDeReintento::de_n8n();
        assert_eq!(SinConfirmar.verificada(true, 3, &p).unwrap(), Publicada);
        assert_eq!(SinConfirmar.verificada(false, 1, &p).unwrap(), Reintento);
        assert_eq!(SinConfirmar.verificada(false, 2, &p).unwrap(), Reintento);
        assert_eq!(SinConfirmar.verificada(false, 3, &p).unwrap(), Fallida);
    }

    #[test]
    fn publicada_y_cancelada_son_finales() {
        let finales: Vec<_> = TODOS.into_iter().filter(|e| e.es_final()).collect();
        assert_eq!(finales, vec![Publicada, Cancelada]);
    }

    // Aceptación: 023-R10
    #[test]
    fn la_ubicacion_vale_segun_la_red() {
        use Plataforma::*;
        for red in [Instagram, Facebook] {
            assert!(Ubicacion::Feed.vale_en(red) && Ubicacion::Historia.vale_en(red));
            assert!(!Ubicacion::Reel.vale_en(red));
        }
        assert!(Ubicacion::Feed.vale_en(Tiktok));
        assert!(!Ubicacion::Historia.vale_en(Tiktok) && !Ubicacion::Reel.vale_en(Tiktok));
        assert!(Ubicacion::desde_texto("story").is_err());
    }

    #[test]
    fn la_politica_pide_al_menos_un_intento() {
        assert!(PoliticaDeReintento::nueva(0, Duration::ZERO).is_err());
        assert!(PoliticaDeReintento::nueva(1, Duration::seconds(-1)).is_err());
        let p = PoliticaDeReintento::de_n8n();
        assert_eq!(
            (p.max_intentos(), p.espera_para_verificar()),
            (3, Duration::minutes(5))
        );
    }
}
