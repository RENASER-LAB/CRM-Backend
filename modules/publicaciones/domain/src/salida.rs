//! Lo que tiene que cumplir una pieza para poder salir (023-R5, R17 y R18): las faltas de `loQueFalta` del prototipo
//! (`piezas.ts:177-192`), los límites de cada red copiados de n8n y la hora no pasada. [`validar_salida`] junta todas las faltas
//! en una lista, en palabras de negocio, para responderlas juntas (422) sin escribir nada. Sin hora del sistema (ARCH-05): la
//! hora de ahora la pone quien llama.

use crate::destino::Ubicacion;
use crate::red::{Plataforma, ReglaRed};
use crate::texto::largo;
use std::fmt;
use time::OffsetDateTime;

/// Los límites de una red, como datos de la red y en un solo lugar (023-R17). Los de Instagram y TikTok son los de n8n
/// (`build_workflows.py:4818-4822` y `5911-5929`); los de Facebook quedan sin fijar hasta leer su documentación oficial (regla «no
/// inventar»): mientras tanto, Facebook usa solo el tope de `reglas_red` de la marca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitesRed {
    /// Caracteres del texto (en TikTok, la descripción).
    pub max_texto: Option<usize>,
    /// Caracteres del título (solo TikTok).
    pub max_titulo: Option<usize>,
    /// Láminas (fotos) de una publicación.
    pub max_laminas: Option<usize>,
}

impl LimitesRed {
    /// Los límites de `red`.
    pub const fn de(red: Plataforma) -> Self {
        match red {
            Plataforma::Instagram => Self {
                max_texto: Some(2200),
                max_titulo: None,
                max_laminas: Some(10),
            },
            Plataforma::Tiktok => Self {
                max_texto: Some(4000),
                max_titulo: Some(90),
                max_laminas: Some(35),
            },
            Plataforma::Facebook => Self {
                max_texto: None,
                max_titulo: None,
                max_laminas: None,
            },
        }
    }
}

/// Rango de láminas de un carrusel para poder salir (`loQueFalta`, `piezas.ts:181`).
pub const LAMINAS_DE_CARRUSEL: (usize, usize) = (3, 10);

/// Algo que impide que la pieza salga. Cada una se muestra en palabras de negocio ([`fmt::Display`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Falta {
    SinLaminas,
    LaminaSinImagen {
        orden: u16,
    },
    CarruselFueraDeRango {
        llegaron: usize,
    },
    TextoVacio,
    SinDestinos,
    CanalNoDisponible {
        canal: String,
    },
    CanalDesconectado {
        canal: String,
    },
    CanalDeOtraMarca {
        canal: String,
    },
    UbicacionNoValida {
        red: &'static str,
        ubicacion: &'static str,
    },
    TextoLargo {
        red: &'static str,
        maximo: usize,
    },
    TituloLargo {
        red: &'static str,
        maximo: usize,
    },
    HashtagsDeMas {
        red: &'static str,
        maximo: usize,
    },
    LaminasDeMas {
        red: &'static str,
        maximo: usize,
    },
    HoraPasada,
}

impl fmt::Display for Falta {
    /// El texto que ve Coordinación, como el del prototipo.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SinLaminas => f.write_str("Falta al menos una lámina."),
            Self::LaminaSinImagen { orden } => write!(f, "La lámina {orden} no tiene imagen."),
            Self::CarruselFueraDeRango { llegaron } => write!(
                f,
                "Un carrusel lleva de {} a {} láminas y tiene {llegaron}.",
                LAMINAS_DE_CARRUSEL.0, LAMINAS_DE_CARRUSEL.1
            ),
            Self::TextoVacio => f.write_str("Falta el texto."),
            Self::SinDestinos => f.write_str("Elige al menos una cuenta."),
            Self::CanalNoDisponible { canal } => write!(f, "La cuenta {canal} no existe en la empresa."),
            Self::CanalDesconectado { canal } => write!(f, "La cuenta {canal} está desconectada."),
            Self::CanalDeOtraMarca { canal } => write!(f, "La cuenta {canal} es de otra marca."),
            Self::UbicacionNoValida { red, ubicacion } => write!(f, "En {red} no se publica en {ubicacion}."),
            Self::TextoLargo { red, maximo } => write!(f, "El texto pasa de {maximo} caracteres en {red}."),
            Self::TituloLargo { red, maximo } => write!(f, "El título pasa de {maximo} caracteres en {red}."),
            Self::HashtagsDeMas { red, maximo } => write!(f, "Pasa de {maximo} hashtags en {red}."),
            Self::LaminasDeMas { red, maximo } => write!(f, "Pasa de {maximo} láminas en {red}."),
            Self::HoraPasada => f.write_str("Elige una fecha que no haya pasado."),
        }
    }
}

/// La pieza tal como se valida: formato como texto (la base admite cinco), texto y título, cuántos hashtags y, por lámina en
/// orden, si ya tiene imagen.
#[derive(Debug, Clone, Copy)]
pub struct PiezaParaSalir<'a> {
    pub formato: &'a str,
    pub titulo: &'a str,
    pub texto: &'a str,
    pub hashtags: usize,
    pub laminas_con_imagen: &'a [bool],
}

/// Un destino tal como se valida. `canal` es su nombre (para el mensaje); `existe`, `conectado` y `de_la_marca` los dice el
/// módulo de canales; `regla` es la de `reglas_red` de la marca para esa red y formato, si la configuró.
#[derive(Debug, Clone)]
pub struct DestinoParaSalir {
    pub canal: String,
    pub existe: bool,
    pub red: Option<Plataforma>,
    pub ubicacion: Ubicacion,
    pub conectado: bool,
    pub de_la_marca: bool,
    pub regla: Option<ReglaRed>,
}

/// Las faltas de la pieza misma (`loQueFalta`): láminas con imagen, rango del carrusel y texto no vacío.
fn faltas_de_la_pieza(pieza: &PiezaParaSalir<'_>, faltas: &mut Vec<Falta>) {
    if pieza.laminas_con_imagen.is_empty() {
        faltas.push(Falta::SinLaminas);
    }
    for (orden, lista) in (1u16..).zip(pieza.laminas_con_imagen) {
        if !lista {
            faltas.push(Falta::LaminaSinImagen { orden });
        }
    }
    let n = pieza.laminas_con_imagen.len();
    if pieza.formato == "carrusel" && !(LAMINAS_DE_CARRUSEL.0..=LAMINAS_DE_CARRUSEL.1).contains(&n) {
        faltas.push(Falta::CarruselFueraDeRango { llegaron: n });
    }
    if pieza.texto.trim().is_empty() {
        faltas.push(Falta::TextoVacio);
    }
}

/// Las faltas de un destino: el canal (existe, conectado, de la marca), la ubicación en su red y los topes de texto, título,
/// hashtags y láminas (la regla de la marca y los límites de la red).
fn faltas_del_destino(pieza: &PiezaParaSalir<'_>, d: &DestinoParaSalir, faltas: &mut Vec<Falta>) {
    let canal = d.canal.clone();
    let Some(red) = d.red.filter(|_| d.existe) else {
        faltas.push(Falta::CanalNoDisponible { canal });
        return;
    };
    if !d.conectado {
        faltas.push(Falta::CanalDesconectado { canal: canal.clone() });
    }
    if !d.de_la_marca {
        faltas.push(Falta::CanalDeOtraMarca { canal });
    }
    let nombre = red.como_texto();
    if !d.ubicacion.vale_en(red) {
        faltas.push(Falta::UbicacionNoValida {
            red: nombre,
            ubicacion: d.ubicacion.como_texto(),
        });
    }
    let limites = LimitesRed::de(red);
    let topes_de_texto = [limites.max_texto, d.regla.map(|r| r.max_caracteres())];
    if let Some(maximo) = topes_de_texto.into_iter().flatten().min()
        && largo(pieza.texto) > maximo
    {
        faltas.push(Falta::TextoLargo { red: nombre, maximo });
    }
    if let Some(maximo) = limites.max_titulo
        && largo(pieza.titulo) > maximo
    {
        faltas.push(Falta::TituloLargo { red: nombre, maximo });
    }
    if let Some(maximo) = d.regla.map(|r| r.max_hashtags())
        && pieza.hashtags > maximo
    {
        faltas.push(Falta::HashtagsDeMas { red: nombre, maximo });
    }
    if let Some(maximo) = limites.max_laminas
        && pieza.laminas_con_imagen.len() > maximo
    {
        faltas.push(Falta::LaminasDeMas { red: nombre, maximo });
    }
}

/// ¿Puede salir la pieza por esos destinos a la hora `hora`, siendo `ahora`? Junta todas las faltas (023-R5): la pieza, al menos
/// un destino, cada destino y la hora no pasada (R18). Vacío = puede salir.
pub fn validar_salida(
    pieza: &PiezaParaSalir<'_>,
    destinos: &[DestinoParaSalir],
    hora: OffsetDateTime,
    ahora: OffsetDateTime,
) -> Result<(), Vec<Falta>> {
    let mut faltas = Vec::new();
    faltas_de_la_pieza(pieza, &mut faltas);
    if destinos.is_empty() {
        faltas.push(Falta::SinDestinos);
    }
    for d in destinos {
        faltas_del_destino(pieza, d, &mut faltas);
    }
    if hora < ahora {
        faltas.push(Falta::HoraPasada);
    }
    if faltas.is_empty() { Ok(()) } else { Err(faltas) }
}

/// Las faltas que solo dependen del canal y la ubicación, para fijar destinos antes de aprobar (sin mirar la pieza): existe,
/// conectado, de la marca y ubicación válida en su red. Lo usa el caso de uso de fijar destinos.
pub fn validar_destino(d: &DestinoParaSalir) -> Result<(), Vec<Falta>> {
    let pieza = PiezaParaSalir {
        formato: "",
        titulo: "",
        texto: "",
        hashtags: 0,
        laminas_con_imagen: &[],
    };
    let mut faltas = Vec::new();
    faltas_del_destino(&pieza, d, &mut faltas);
    if faltas.is_empty() { Ok(()) } else { Err(faltas) }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use time::Duration;

    /// 2026-12-17 15:00 UTC.
    const AHORA: OffsetDateTime = match OffsetDateTime::from_unix_timestamp(1_797_519_600) {
        Ok(t) => t,
        Err(_) => OffsetDateTime::UNIX_EPOCH,
    };

    /// Arma la pieza que recibe validar_salida con las imágenes de la prueba.
    fn pieza<'a>(formato: &'a str, texto: &'a str, laminas: &'a [bool]) -> PiezaParaSalir<'a> {
        PiezaParaSalir {
            formato,
            titulo: "Cómo fijar tu precio",
            texto,
            hashtags: 3,
            laminas_con_imagen: laminas,
        }
    }

    /// Prepara un destino conectado para probar las restricciones de cada red.
    fn destino(red: Plataforma, ubicacion: Ubicacion) -> DestinoParaSalir {
        DestinoParaSalir {
            canal: "@escuela".into(),
            existe: true,
            red: Some(red),
            ubicacion,
            conectado: true,
            de_la_marca: true,
            regla: None,
        }
    }

    /// Ejecuta validar_salida con el reloj fijo para comparar las faltas.
    fn faltas(p: &PiezaParaSalir<'_>, d: &[DestinoParaSalir], hora: OffsetDateTime) -> Vec<Falta> {
        validar_salida(p, d, hora, AHORA).err().unwrap_or_default()
    }

    // Aceptación: 023-R5
    #[test]
    fn una_pieza_completa_con_un_destino_valido_puede_salir() {
        let p = pieza("carrusel", "Tu precio dice quién eres.", &[true, true, true]);
        assert!(
            validar_salida(
                &p,
                &[destino(Plataforma::Instagram, Ubicacion::Feed)],
                AHORA,
                AHORA
            )
            .is_ok()
        );
    }

    #[test]
    fn cada_falta_de_la_pieza_se_dice() {
        let d = [destino(Plataforma::Instagram, Ubicacion::Feed)];
        assert_eq!(
            faltas(&pieza("imagen", "t", &[]), &d, AHORA),
            vec![Falta::SinLaminas]
        );
        assert_eq!(
            faltas(&pieza("carrusel", "t", &[true, false, true]), &d, AHORA),
            vec![Falta::LaminaSinImagen { orden: 2 }]
        );
        assert_eq!(
            faltas(&pieza("carrusel", "t", &[true, true]), &d, AHORA),
            vec![Falta::CarruselFueraDeRango { llegaron: 2 }]
        );
        assert_eq!(
            faltas(&pieza("imagen", "  ", &[true]), &d, AHORA),
            vec![Falta::TextoVacio]
        );
        assert_eq!(
            faltas(&pieza("imagen", "t", &[true]), &[], AHORA),
            vec![Falta::SinDestinos]
        );
        assert_eq!(
            faltas(&pieza("imagen", "t", &[true]), &d, AHORA - Duration::minutes(1)),
            vec![Falta::HoraPasada]
        );
    }

    #[test]
    fn cada_falta_del_canal_se_dice() {
        let p = pieza("imagen", "t", &[true]);
        let mut d = destino(Plataforma::Instagram, Ubicacion::Feed);
        d.conectado = false;
        d.de_la_marca = false;
        assert_eq!(
            faltas(&p, &[d], AHORA),
            vec![
                Falta::CanalDesconectado {
                    canal: "@escuela".into()
                },
                Falta::CanalDeOtraMarca {
                    canal: "@escuela".into()
                }
            ]
        );
        let mut ajeno = destino(Plataforma::Instagram, Ubicacion::Feed);
        ajeno.existe = false;
        assert_eq!(
            faltas(&p, &[ajeno], AHORA),
            vec![Falta::CanalNoDisponible {
                canal: "@escuela".into()
            }]
        );
        assert_eq!(
            faltas(&p, &[destino(Plataforma::Tiktok, Ubicacion::Historia)], AHORA),
            vec![Falta::UbicacionNoValida {
                red: "tiktok",
                ubicacion: "historia"
            }]
        );
    }

    // Aceptación: 023-R17
    #[test]
    fn los_limites_de_la_red_valen_en_el_borde_y_fallan_uno_mas() {
        let en_el_borde = "a".repeat(2200);
        let uno_mas = "a".repeat(2201);
        let ig = [destino(Plataforma::Instagram, Ubicacion::Feed)];
        assert!(faltas(&pieza("imagen", &en_el_borde, &[true]), &ig, AHORA).is_empty());
        assert_eq!(
            faltas(&pieza("imagen", &uno_mas, &[true]), &ig, AHORA),
            vec![Falta::TextoLargo {
                red: "instagram",
                maximo: 2200
            }]
        );
        let once = [true; 11];
        assert_eq!(
            faltas(&pieza("imagen", "t", &once), &ig, AHORA),
            vec![Falta::LaminasDeMas {
                red: "instagram",
                maximo: 10
            }]
        );
        let tiktok = [destino(Plataforma::Tiktok, Ubicacion::Feed)];
        let mut largo_titulo = pieza("imagen", "t", &[true]);
        let titulo = "t".repeat(91);
        largo_titulo.titulo = &titulo;
        assert_eq!(
            faltas(&largo_titulo, &tiktok, AHORA),
            vec![Falta::TituloLargo {
                red: "tiktok",
                maximo: 90
            }]
        );
        assert!(faltas(&pieza("imagen", &"a".repeat(4000), &[true]), &tiktok, AHORA).is_empty());
        assert_eq!(
            LimitesRed::de(Plataforma::Facebook).max_texto,
            None,
            "Facebook sin fijar"
        );
    }

    #[test]
    fn la_regla_de_la_marca_tambien_manda() {
        let mut d = destino(Plataforma::Facebook, Ubicacion::Feed);
        d.regla = Some(ReglaRed::nueva(Plataforma::Facebook, 2, 10).unwrap());
        assert_eq!(
            faltas(&pieza("imagen", "once letras", &[true]), &[d], AHORA),
            vec![
                Falta::TextoLargo {
                    red: "facebook",
                    maximo: 10
                },
                Falta::HashtagsDeMas {
                    red: "facebook",
                    maximo: 2
                }
            ]
        );
    }

    #[test]
    fn las_faltas_se_dicen_en_palabras_de_negocio() {
        assert_eq!(
            Falta::HoraPasada.to_string(),
            "Elige una fecha que no haya pasado."
        );
        assert_eq!(
            Falta::CarruselFueraDeRango { llegaron: 2 }.to_string(),
            "Un carrusel lleva de 3 a 10 láminas y tiene 2."
        );
    }

    #[test]
    fn validar_un_destino_solo_mira_canal_y_ubicacion() {
        assert!(validar_destino(&destino(Plataforma::Facebook, Ubicacion::Historia)).is_ok());
        assert!(validar_destino(&destino(Plataforma::Facebook, Ubicacion::Reel)).is_err());
    }
}
