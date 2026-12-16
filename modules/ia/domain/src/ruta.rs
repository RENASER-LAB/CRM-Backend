//! La ruta: qué conexión y qué modelo usa cada tarea, por empresa o por marca, con una principal y un respaldo. Aquí vive
//! la regla de cuál usar ([`elegir_ruta`]): la marca antes que la empresa, y el respaldo solo si está activo.

use crate::conexion::{Conexion, Disponibilidad};
use crate::valores::{Metodo, Orden, Proveedor, TareaIa};
use kernel::MarcaId;
use time::OffsetDateTime;

/// Largo máximo del nombre del modelo (el CHECK de `ia_rutas`).
const MAX_MODELO: usize = 100;

/// Por qué una ruta no es válida.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorRuta {
    /// El nombre del modelo está vacío o es demasiado largo.
    #[error("el modelo de la ruta tiene que tener entre 1 y {MAX_MODELO} caracteres")]
    ModeloInvalido,
    /// El chatbot solo va con DeepSeek y clave de API.
    #[error("el chatbot solo va con DeepSeek y clave de API")]
    ChatbotSoloDeepseekConClave,
    /// Los vectores (embeddings) solo van con clave de API.
    #[error("los embeddings solo van con clave de API")]
    EmbeddingsSoloConClave,
}

/// Los datos de una ruta tal como vienen de la base, con su conexión ya validada.
#[derive(Debug, Clone)]
pub struct DatosRuta {
    pub tarea: TareaIa,
    /// `None` = vale para toda la empresa.
    pub marca: Option<MarcaId>,
    pub orden: Orden,
    pub modelo: String,
    pub conexion: Conexion,
}

/// Una ruta: para una tarea (y quizá una marca), qué conexión y qué modelo, en qué lugar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ruta {
    tarea: TareaIa,
    marca: Option<MarcaId>,
    orden: Orden,
    modelo: String,
    conexion: Conexion,
}

impl Ruta {
    /// Valida las reglas del diseño: el chatbot solo con DeepSeek y clave de API, los embeddings solo con clave, y un
    /// modelo con nombre. Las mismas reglas las exigen los CHECK de `ia_rutas`; aquí fallan antes de llamar.
    pub fn nueva(datos: DatosRuta) -> Result<Self, ErrorRuta> {
        let modelo = datos.modelo.trim();
        if modelo.is_empty() || modelo.chars().count() > MAX_MODELO {
            return Err(ErrorRuta::ModeloInvalido);
        }
        let (proveedor, metodo) = (datos.conexion.proveedor(), datos.conexion.metodo());
        match datos.tarea {
            TareaIa::Chatbot if proveedor != Proveedor::Deepseek || metodo != Metodo::ClaveApi => {
                return Err(ErrorRuta::ChatbotSoloDeepseekConClave);
            }
            TareaIa::Embeddings if metodo != Metodo::ClaveApi => {
                return Err(ErrorRuta::EmbeddingsSoloConClave);
            }
            _ => {}
        }
        Ok(Self {
            tarea: datos.tarea,
            marca: datos.marca,
            orden: datos.orden,
            modelo: modelo.to_owned(),
            conexion: datos.conexion,
        })
    }

    pub const fn tarea(&self) -> TareaIa {
        self.tarea
    }

    pub const fn marca(&self) -> Option<MarcaId> {
        self.marca
    }

    pub const fn orden(&self) -> Orden {
        self.orden
    }

    pub fn modelo(&self) -> &str {
        &self.modelo
    }

    pub const fn conexion(&self) -> &Conexion {
        &self.conexion
    }
}

/// Por qué no hay una ruta que se pueda usar ahora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoSinRuta {
    /// La conexión principal está sin cupo hasta esa hora y no hay respaldo activo.
    SinCupo { vuelve_en: OffsetDateTime },
    /// La sesión de la principal venció y no hay respaldo activo.
    SesionVencida,
    /// No hay rutas para la tarea, o sus conexiones están por vincular o revocadas.
    NoHay,
}

/// Elige la ruta que se usa ahora, sin llamar a nadie. La marca va antes que la empresa: si la marca tiene rutas para la
/// tarea, valen solo esas; si no, las de la empresa. La principal se usa si su conexión está activa (o si estaba sin cupo
/// y su hora ya pasó). El respaldo se usa **solo si su conexión está activa**: una clave de API apagada nunca entra sola
/// cuando se acaba el cupo de la suscripción (decisión del dueño, 2026-12-15). Si ninguna sirve, dice por qué según la
/// principal. La usa el caso de uso `EjecutorIa` antes de cada llamada.
pub fn elegir_ruta(
    rutas: &[Ruta],
    marca: Option<MarcaId>,
    ahora: OffsetDateTime,
) -> Result<&Ruta, MotivoSinRuta> {
    let de_la_marca = || rutas.iter().filter(|r| marca.is_some() && r.marca == marca);
    let grupo: Vec<&Ruta> = if de_la_marca().next().is_some() {
        de_la_marca().collect()
    } else {
        rutas.iter().filter(|r| r.marca.is_none()).collect()
    };
    let mut motivo = None;
    for orden in [Orden::Principal, Orden::Respaldo] {
        let Some(ruta) = grupo.iter().copied().find(|r| r.orden == orden) else {
            continue;
        };
        match (orden, ruta.conexion.disponibilidad(ahora)) {
            (_, Disponibilidad::Libre { recupera_cupo: false }) => return Ok(ruta),
            (Orden::Principal, Disponibilidad::Libre { recupera_cupo: true }) => return Ok(ruta),
            (Orden::Principal, Disponibilidad::SinCupo { vuelve_en }) => {
                motivo = Some(MotivoSinRuta::SinCupo { vuelve_en });
            }
            (Orden::Principal, Disponibilidad::Vencida) => motivo = Some(MotivoSinRuta::SesionVencida),
            // El respaldo que no está activo, y la principal apagada, no se usan.
            _ => {}
        }
    }
    Err(motivo.unwrap_or(MotivoSinRuta::NoHay))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::conexion::DatosConexion;
    use crate::valores::{ConexionId, EstadoConexion};
    use uuid::Uuid;

    const AHORA: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

    fn conexion(n: u128, metodo: Metodo, estado: EstadoConexion, cupo: Option<OffsetDateTime>) -> Conexion {
        Conexion::cargar(DatosConexion {
            id: ConexionId::desde(Uuid::from_u128(n)),
            proveedor: Proveedor::Openai,
            metodo,
            estado,
            cupo_vuelve_en: cupo,
            secreto_ref: Some(format!("secreto-{n}")),
        })
        .unwrap()
    }

    fn ruta(marca: Option<MarcaId>, orden: Orden, conexion: Conexion) -> Ruta {
        Ruta::nueva(DatosRuta {
            tarea: TareaIa::Imagen,
            marca,
            orden,
            modelo: "gpt-image-2".into(),
            conexion,
        })
        .unwrap()
    }

    fn marca(m: u128) -> Option<MarcaId> {
        Some(MarcaId::desde(Uuid::from_u128(m)))
    }

    fn activa(n: u128) -> Conexion {
        conexion(n, Metodo::Siwc, EstadoConexion::Activa, None)
    }

    fn id_de(r: &Ruta) -> u128 {
        r.conexion().id().valor().as_u128()
    }

    #[test]
    fn la_ruta_de_la_marca_va_antes_que_la_de_la_empresa() {
        let rutas = [
            ruta(None, Orden::Principal, activa(1)),
            ruta(marca(7), Orden::Principal, activa(2)),
        ];
        assert_eq!(id_de(elegir_ruta(&rutas, marca(7), AHORA).unwrap()), 2);
        // Otra marca, o sin marca, usa la de la empresa.
        assert_eq!(id_de(elegir_ruta(&rutas, marca(8), AHORA).unwrap()), 1);
        assert_eq!(id_de(elegir_ruta(&rutas, None, AHORA).unwrap()), 1);
    }

    #[test]
    fn si_la_marca_tiene_rutas_no_se_cae_a_la_de_la_empresa() {
        // La marca tiene su principal sin cupo: no se usa la de la empresa (podría ser otra cuenta de pago).
        let hasta = AHORA + time::Duration::hours(2);
        let rutas = [
            ruta(None, Orden::Principal, activa(1)),
            ruta(
                marca(7),
                Orden::Principal,
                conexion(2, Metodo::Siwc, EstadoConexion::SinCupo, Some(hasta)),
            ),
        ];
        assert_eq!(
            elegir_ruta(&rutas, marca(7), AHORA),
            Err(MotivoSinRuta::SinCupo { vuelve_en: hasta })
        );
    }

    #[test]
    fn la_principal_activa_gana_aunque_haya_respaldo_activo() {
        let rutas = [
            ruta(
                None,
                Orden::Respaldo,
                conexion(2, Metodo::ClaveApi, EstadoConexion::Activa, None),
            ),
            ruta(None, Orden::Principal, activa(1)),
        ];
        assert_eq!(id_de(elegir_ruta(&rutas, None, AHORA).unwrap()), 1);
    }

    #[test]
    fn sin_cupo_el_respaldo_solo_entra_si_esta_activo() {
        let hasta = AHORA + time::Duration::hours(1);
        let sin_cupo = conexion(1, Metodo::Siwc, EstadoConexion::SinCupo, Some(hasta));
        // Respaldo apagado (por vincular): no se usa, se espera.
        let apagado = conexion(2, Metodo::ClaveApi, EstadoConexion::PorVincular, None);
        let rutas = [
            ruta(None, Orden::Principal, sin_cupo.clone()),
            ruta(None, Orden::Respaldo, apagado),
        ];
        assert_eq!(
            elegir_ruta(&rutas, None, AHORA),
            Err(MotivoSinRuta::SinCupo { vuelve_en: hasta })
        );
        // Respaldo revocado: tampoco.
        let revocado = conexion(2, Metodo::ClaveApi, EstadoConexion::Revocada, None);
        let rutas = [
            ruta(None, Orden::Principal, sin_cupo.clone()),
            ruta(None, Orden::Respaldo, revocado),
        ];
        assert!(elegir_ruta(&rutas, None, AHORA).is_err());
        // Respaldo activo (el dueño lo encendió): sí.
        let encendido = conexion(2, Metodo::ClaveApi, EstadoConexion::Activa, None);
        let rutas = [
            ruta(None, Orden::Principal, sin_cupo),
            ruta(None, Orden::Respaldo, encendido),
        ];
        assert_eq!(id_de(elegir_ruta(&rutas, None, AHORA).unwrap()), 2);
    }

    #[test]
    fn un_respaldo_sin_cupo_aunque_su_hora_paso_no_cuenta_como_activo() {
        let paso = AHORA - time::Duration::hours(1);
        let rutas = [
            ruta(
                None,
                Orden::Principal,
                conexion(1, Metodo::Siwc, EstadoConexion::Vencida, None),
            ),
            ruta(
                None,
                Orden::Respaldo,
                conexion(2, Metodo::ClaveApi, EstadoConexion::SinCupo, Some(paso)),
            ),
        ];
        assert_eq!(
            elegir_ruta(&rutas, None, AHORA),
            Err(MotivoSinRuta::SesionVencida)
        );
    }

    #[test]
    fn la_principal_sin_cupo_cuya_hora_paso_se_vuelve_a_intentar() {
        let paso = AHORA - time::Duration::minutes(1);
        let rutas = [ruta(
            None,
            Orden::Principal,
            conexion(1, Metodo::Siwc, EstadoConexion::SinCupo, Some(paso)),
        )];
        assert_eq!(id_de(elegir_ruta(&rutas, None, AHORA).unwrap()), 1);
    }

    #[test]
    fn sin_rutas_o_con_todo_apagado_no_hay_ruta() {
        assert_eq!(elegir_ruta(&[], None, AHORA), Err(MotivoSinRuta::NoHay));
        let rutas = [ruta(
            None,
            Orden::Principal,
            conexion(1, Metodo::Siwc, EstadoConexion::PorVincular, None),
        )];
        assert_eq!(elegir_ruta(&rutas, None, AHORA), Err(MotivoSinRuta::NoHay));
        // Una ruta de otra marca no sirve a una marca que no tiene la suya ni la de la empresa.
        let rutas = [ruta(marca(7), Orden::Principal, activa(1))];
        assert_eq!(elegir_ruta(&rutas, marca(8), AHORA), Err(MotivoSinRuta::NoHay));
    }

    #[test]
    fn el_chatbot_solo_va_con_deepseek_y_clave_y_los_embeddings_solo_con_clave() {
        let datos = |tarea, conexion| DatosRuta {
            tarea,
            marca: None,
            orden: Orden::Principal,
            modelo: "m".into(),
            conexion,
        };
        let suscripcion = activa(1);
        let openai_clave = conexion(2, Metodo::ClaveApi, EstadoConexion::Activa, None);
        let deepseek_clave = Conexion::cargar(DatosConexion {
            id: ConexionId::desde(Uuid::from_u128(3)),
            proveedor: Proveedor::Deepseek,
            metodo: Metodo::ClaveApi,
            estado: EstadoConexion::Activa,
            cupo_vuelve_en: None,
            secreto_ref: Some("k".into()),
        })
        .unwrap();
        assert_eq!(
            Ruta::nueva(datos(TareaIa::Chatbot, suscripcion.clone())),
            Err(ErrorRuta::ChatbotSoloDeepseekConClave)
        );
        assert_eq!(
            Ruta::nueva(datos(TareaIa::Chatbot, openai_clave.clone())),
            Err(ErrorRuta::ChatbotSoloDeepseekConClave)
        );
        assert!(Ruta::nueva(datos(TareaIa::Chatbot, deepseek_clave)).is_ok());
        assert_eq!(
            Ruta::nueva(datos(TareaIa::Embeddings, suscripcion)),
            Err(ErrorRuta::EmbeddingsSoloConClave)
        );
        assert!(Ruta::nueva(datos(TareaIa::Embeddings, openai_clave)).is_ok());
    }

    #[test]
    fn el_modelo_tiene_que_tener_nombre() {
        for modelo in ["", "   ", &"m".repeat(101)] {
            let r = Ruta::nueva(DatosRuta {
                tarea: TareaIa::Texto,
                marca: None,
                orden: Orden::Principal,
                modelo: modelo.to_owned(),
                conexion: activa(1),
            });
            assert_eq!(r, Err(ErrorRuta::ModeloInvalido));
        }
    }
}
