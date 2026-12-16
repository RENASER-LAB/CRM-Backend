//! La sesión de un trabajo del agente: las tres cosas que el arnés le pide al modelo (redactar con JSON validado, pintar y
//! juzgar), cada una contada contra los topes. El modelo solo devuelve texto o imágenes; aquí se valida y se decide. Un JSON
//! inválido gasta un reintento y luego falla; el cupo y la sesión se devuelven tal cual para que el trabajador espere o
//! avise. La usan `carrusel`, `post` y `flyer`; usa los puertos de modelos, prompts y el reloj.

use super::error::ErrorProducir;
use super::topes::Presupuesto;
use crate::ports::outbound::{
    ClavePrompt, ErrorModelo, Imagen, MarcaDeTrabajo, Modelos, PedidoJuicio, PedidoPintura, PedidoRedaccion,
    Prompts, Reloj,
};
use kernel::EmpresaId;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

/// Intentos para obtener una salida válida del modelo: el primero y un solo reintento.
const INTENTOS_DE_SALIDA: u8 = 2;
/// Tipo de las imágenes que produce el arnés.
pub(super) const PNG: &str = "image/png";
/// Medidas en píxeles: el feed 4:5 (carrusel, post y flyer) y la historia 9:16 del flyer.
pub(super) const ANCHO: u32 = 1080;
pub(super) const ALTO_FEED: u32 = 1350;
pub(super) const ALTO_HISTORIA: u32 = 1920;

/// El encargo como lo esperan los prompts de n8n: el JSON dentro de una etiqueta (`<encargo>…</encargo>`).
fn con_etiqueta(etiqueta: &str, datos: &Value) -> String {
    let cuerpo = serde_json::to_string_pretty(datos).unwrap_or_else(|_| datos.to_string());
    format!("<{etiqueta}>\n{cuerpo}\n</{etiqueta}>")
}

/// Lo que comparten los pasos de un trabajo: la empresa, la marca, los puertos y lo que ya gastó.
pub(super) struct Sesion<'a, M, P, R> {
    pub empresa: EmpresaId,
    pub marca: &'a MarcaDeTrabajo,
    pub modelos: &'a M,
    pub prompts: &'a P,
    pub reloj: &'a R,
    pub presupuesto: Presupuesto,
}

impl<M: Modelos, P: Prompts, R: Reloj> Sesion<'_, M, P, R> {
    /// Cuenta un paso contra el tope de pasos y de tiempo (con la hora del reloj).
    fn gastar_paso(&mut self) -> Result<(), ErrorProducir> {
        self.presupuesto.gastar_paso(self.reloj.ahora())
    }

    /// Redacta con el prompt `clave`: arma el pedido (instrucciones, encargo y esquema), llama al modelo y convierte el
    /// JSON en `T`. Si la salida no es JSON válido, no cumple `validar` o el modelo dice que no cumplió el esquema, hace un
    /// reintento con el motivo en el encargo; luego falla con [`ErrorProducir::SalidaInvalida`]. Cada intento cuenta un paso.
    pub async fn redactar<T: DeserializeOwned>(
        &mut self,
        clave: ClavePrompt,
        paso: &'static str,
        etiqueta: &'static str,
        mut encargo: Value,
        validar: impl Fn(&T) -> Result<(), String>,
    ) -> Result<T, ErrorProducir> {
        let prompt = self.prompts.vigente(clave);
        let mut motivo = String::new();
        for intento in 1..=INTENTOS_DE_SALIDA {
            if intento > 1
                && let Some(o) = encargo.as_object_mut()
            {
                o.insert("correccion_obligatoria".into(), json!(format!(
                    "Tu respuesta anterior no sirvió: {motivo}. Responde otra vez solo con el JSON pedido."
                )));
            }
            self.gastar_paso()?;
            let respuesta = self
                .modelos
                .redactar(
                    self.empresa,
                    PedidoRedaccion {
                        marca: Some(self.marca.id),
                        instrucciones: prompt.texto.to_owned(),
                        encargo: con_etiqueta(etiqueta, &encargo),
                        esquema_json: prompt.esquema_json.map(str::to_owned),
                    },
                )
                .await;
            motivo = match respuesta {
                Ok(texto) => match serde_json::from_str::<T>(&texto) {
                    Ok(valor) => match validar(&valor) {
                        Ok(()) => return Ok(valor),
                        Err(m) => m,
                    },
                    Err(e) => format!("el JSON no cumple el formato ({e})"),
                },
                Err(ErrorModelo::SalidaInvalida) => "no cumple el esquema".into(),
                Err(otro) => return Err(otro.into()),
            };
        }
        Err(ErrorProducir::SalidaInvalida { paso, motivo })
    }

    /// Pinta una imagen: cuenta un paso y una imagen y llama al modelo; `referencias` van con el pedido (la lámina anterior
    /// o la que se corrige). Devuelve el PNG.
    pub async fn pintar(
        &mut self,
        prompt: String,
        referencias: Vec<Vec<u8>>,
        ancho: u32,
        alto: u32,
    ) -> Result<Vec<u8>, ErrorProducir> {
        self.gastar_paso()?;
        self.presupuesto.gastar_imagen()?;
        let referencias = referencias
            .into_iter()
            .map(|bytes| Imagen {
                tipo_mime: PNG.into(),
                bytes,
            })
            .collect();
        Ok(self
            .modelos
            .pintar(
                self.empresa,
                PedidoPintura {
                    marca: Some(self.marca.id),
                    prompt,
                    referencias,
                    ancho,
                    alto,
                },
            )
            .await?)
    }

    /// Juzga una imagen con el prompt `clave` (la primera de `imagenes` es la que se revisa) y lee el informe como `T`.
    /// Devuelve `None` si el juez no respondió bien (tiempo, proveedor o JSON roto): como en n8n, eso cuenta como
    /// «no pasa». El cupo, la sesión vencida y la falta de ruta sí se devuelven como error. Cuenta un paso.
    pub async fn juzgar<T: DeserializeOwned>(
        &mut self,
        clave: ClavePrompt,
        etiqueta: &'static str,
        encargo: &Value,
        imagenes: Vec<Vec<u8>>,
    ) -> Result<Option<T>, ErrorProducir> {
        self.gastar_paso()?;
        let prompt = self.prompts.vigente(clave);
        let respuesta = self
            .modelos
            .juzgar(
                self.empresa,
                PedidoJuicio {
                    marca: Some(self.marca.id),
                    instrucciones: prompt.texto.to_owned(),
                    encargo: con_etiqueta(etiqueta, encargo),
                    esquema_json: prompt.esquema_json.map(str::to_owned),
                    imagenes: imagenes
                        .into_iter()
                        .map(|bytes| Imagen {
                            tipo_mime: PNG.into(),
                            bytes,
                        })
                        .collect(),
                },
            )
            .await;
        match respuesta {
            Ok(texto) => Ok(serde_json::from_str::<T>(&texto).ok()),
            Err(ErrorModelo::Tiempo | ErrorModelo::Proveedor | ErrorModelo::SalidaInvalida) => Ok(None),
            Err(otro) => Err(otro.into()),
        }
    }

    /// El prompt vigente de una clave (su texto), para armar los prompts de imagen con huecos.
    pub fn texto_de(&self, clave: ClavePrompt) -> &'static str {
        self.prompts.vigente(clave).texto
    }
}
