//! Adaptador hacia la IA: implementa los tres puertos de modelos del arnés (redactar, juzgar y pintar) con
//! [`ia_api::ServicioIa`], la API pública del módulo de IA. Aquí solo se traducen los tipos: elegir la ruta, la conexión, el
//! turno y registrar el consumo es asunto de IA. Redactar es la tarea «texto»; juzgar, «análisis» (otra ruta, con visión);
//! pintar, «imagen». Lo conecta `apps/api` (T9); lo usa `producir` a través de los puertos.

use ia_api::{ConsultaRutasIa, ErrorIa, ImagenEntrada, PedidoImagen, PedidoTexto, ServicioIa, Tarea};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use publicaciones_application::ports::outbound::{
    ComprobarRutas, ErrorModelo, Imagen, JuzgarImagen, PedidoJuicio, PedidoPintura, PedidoRedaccion,
    PintarImagen, RedactarTexto, TareaDeModelo,
};

/// Los puertos de modelos sobre un [`ServicioIa`].
#[derive(Clone)]
pub struct IaAdaptador<S> {
    servicio: S,
}

impl<S> IaAdaptador<S> {
    /// Envuelve el servicio de IA que arma `apps/api`.
    pub fn nuevo(servicio: S) -> Self {
        Self { servicio }
    }
}

/// Traduce el error de la IA al del arnés. El detalle del almacén va a las trazas, no al arnés.
fn error_del_modelo(e: ErrorIa) -> ErrorModelo {
    match e {
        ErrorIa::SinCupo { vuelve_en } => ErrorModelo::SinCupo { vuelve_en },
        ErrorIa::SesionVencida => ErrorModelo::SesionVencida,
        ErrorIa::SinRuta => ErrorModelo::SinRuta,
        ErrorIa::Tiempo => ErrorModelo::Tiempo,
        ErrorIa::Proveedor => ErrorModelo::Proveedor,
        ErrorIa::SalidaInvalida => ErrorModelo::SalidaInvalida,
        ErrorIa::Almacen(a) => {
            tracing::warn!(error = %a, "el almacén de IA no respondió");
            ErrorModelo::Almacen
        }
    }
}

/// Una imagen del arnés como la pide la API de IA.
fn imagen_de_ia(i: Imagen) -> ImagenEntrada {
    ImagenEntrada {
        tipo_mime: i.tipo_mime,
        bytes: i.bytes,
    }
}

impl<S: ServicioIa> RedactarTexto for IaAdaptador<S> {
    /// Pide texto con la tarea `Texto`; el encargo va como entrada y el esquema, si lo hay, lo hace cumplir la IA.
    async fn redactar(&self, empresa: EmpresaId, pedido: PedidoRedaccion) -> Result<String, ErrorModelo> {
        self.servicio
            .texto(
                empresa,
                PedidoTexto {
                    marca: pedido.marca,
                    tarea: Tarea::Texto,
                    instrucciones: pedido.instrucciones,
                    entrada: pedido.encargo,
                    esquema_json: pedido.esquema_json,
                    imagenes: Vec::new(),
                },
            )
            .await
            .map(|r| r.texto)
            .map_err(error_del_modelo)
    }
}

impl<S: ServicioIa> JuzgarImagen for IaAdaptador<S> {
    /// Pide el juicio con la tarea `Analisis` (el juez con visión, otra ruta que la que redacta); las imágenes viajan con
    /// el pedido, la primera es la que se revisa.
    async fn juzgar(&self, empresa: EmpresaId, pedido: PedidoJuicio) -> Result<String, ErrorModelo> {
        self.servicio
            .texto(
                empresa,
                PedidoTexto {
                    marca: pedido.marca,
                    tarea: Tarea::Analisis,
                    instrucciones: pedido.instrucciones,
                    entrada: pedido.encargo,
                    esquema_json: pedido.esquema_json,
                    imagenes: pedido.imagenes.into_iter().map(imagen_de_ia).collect(),
                },
            )
            .await
            .map(|r| r.texto)
            .map_err(error_del_modelo)
    }
}

impl<S: ServicioIa> PintarImagen for IaAdaptador<S> {
    /// Pide una imagen PNG con la tarea `Imagen`; las referencias van con el pedido.
    async fn pintar(&self, empresa: EmpresaId, pedido: PedidoPintura) -> Result<Vec<u8>, ErrorModelo> {
        self.servicio
            .imagen(
                empresa,
                PedidoImagen {
                    marca: pedido.marca,
                    prompt: pedido.prompt,
                    referencias: pedido.referencias.into_iter().map(imagen_de_ia).collect(),
                    ancho: pedido.ancho,
                    alto: pedido.alto,
                },
            )
            .await
            .map(|r| r.png)
            .map_err(error_del_modelo)
    }
}

impl<S: ConsultaRutasIa> ComprobarRutas for IaAdaptador<S> {
    /// Pregunta a la IA con [`ConsultaRutasIa::tiene_ruta`] (sin llamar a ningún proveedor), con la tarea que corresponde.
    async fn tiene_ruta(
        &self,
        empresa: EmpresaId,
        marca: Option<MarcaId>,
        tarea: TareaDeModelo,
    ) -> Result<bool, ErrorAlmacen> {
        let tarea = match tarea {
            TareaDeModelo::Texto => Tarea::Texto,
            TareaDeModelo::Imagen => Tarea::Imagen,
            TareaDeModelo::Analisis => Tarea::Analisis,
        };
        self.servicio.tiene_ruta(empresa, marca, tarea).await
    }
}
