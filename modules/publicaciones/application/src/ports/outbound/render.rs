//! Puerto de salida de las plantillas de imagen: el servicio `render` (Node, aparte) dibuja las láminas del carrusel con
//! las plantillas de la marca y el flyer en sus dos medidas. Aquí solo están los tipos y el contrato; el adaptador HTTP
//! está en `publicaciones-outbound`. El caso de uso `producir` lo usa en vez de pedirle la imagen a la IA cuando la
//! lámina es de plantilla, y guarda el PNG con el módulo de archivos.

use std::future::Future;

/// Colores que sobreescriben los de la marca. Cada uno es un hexadecimal como `#F7F3EA`; el servicio los valida.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Paleta {
    pub superficie: Option<String>,
    pub oscuro: Option<String>,
    pub tinta: Option<String>,
    pub acento: Option<String>,
}

/// Pedido de láminas de plantilla (`POST /render`). Cada lámina es el objeto JSON que describe la plantilla (tipos
/// `levels-cover`, `level`, `contrast`, `blocks`, `loops`…), tal como lo produce el prompt `carousel_template`: el
/// servicio es quien valida sus campos y responde con el detalle si faltan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoLaminas {
    /// Identificador para las trazas del servicio (hasta 100 caracteres).
    pub id: String,
    /// Clave de marca del servicio (`kelin`, `consulting` o `escuela`).
    pub marca: String,
    /// Familia de plantilla (`niveles`, `contraste`, `bloques` o `ciclos`).
    pub familia: String,
    pub titulo: String,
    /// Una cadena JSON por lámina (un objeto), en el orden en que salen.
    pub laminas: Vec<String>,
    pub paleta: Option<Paleta>,
}

/// La medida de una lámina de flyer: el feed (4:5, 1080x1350) o la historia (9:16, 1080x1920).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectoFlyer {
    Feed4x5,
    Historia9x16,
}

/// Un dato que debe salir exacto en la lámina (fecha, hora, lugar, precio…), con el nombre con que se muestra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatoFlyer {
    pub campo: String,
    pub valor: String,
}

/// Una foto autorizada de una persona que va dentro del flyer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FotoAutorizada {
    /// `image/png`, `image/jpeg` o `image/webp`.
    pub tipo_mime: String,
    pub bytes: Vec<u8>,
}

/// Una lámina del flyer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaminaFlyer {
    pub aspecto: AspectoFlyer,
    /// Posición y total que muestra el encabezado («1 / 2»).
    pub numero: u32,
    pub total: u32,
    pub antetitulo: Option<String>,
    pub titular: String,
    pub apoyo: Option<String>,
    pub puntos: Vec<String>,
    pub datos: Vec<DatoFlyer>,
    pub llamada: Option<String>,
    pub foto: Option<FotoAutorizada>,
    /// Si el flyer exige foto de una persona: sin foto, el servicio marca la lámina como incorrecta.
    pub requiere_persona: bool,
    /// Banderas que el caso de uso quiere dejar en la lámina (el servicio las devuelve en su respuesta).
    pub banderas: Vec<String>,
}

/// Pedido de flyer (`POST /cards`): una o más láminas de la misma marca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoFlyer {
    /// Clave de marca del servicio (`kellin_merma`, `escuela_renaser` o `renaser_consulting`).
    pub marca: String,
    pub laminas: Vec<LaminaFlyer>,
    pub paleta: Option<Paleta>,
}

/// Una lámina dibujada: el PNG y si pasó las comprobaciones del servicio (texto que cabe, tipografía y foto cargadas).
#[derive(Clone, PartialEq, Eq)]
pub struct ImagenRenderizada {
    /// Posición en el pedido, desde 1.
    pub numero: u32,
    pub ancho: u32,
    pub alto: u32,
    pub png: Vec<u8>,
    pub correcta: bool,
}

impl std::fmt::Debug for ImagenRenderizada {
    /// Muestra el tamaño del PNG, nunca los bytes: la lámina puede llevar una foto de una persona.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagenRenderizada")
            .field("numero", &self.numero)
            .field("ancho", &self.ancho)
            .field("alto", &self.alto)
            .field("png", &self.png.len())
            .field("correcta", &self.correcta)
            .finish()
    }
}

/// Lo que el servicio vio mal en una lámina: texto que desborda, tipografía que no cargó, foto que no cargó…
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProblemaRender {
    pub numero: u32,
    pub motivos: Vec<String>,
}

/// Lo que devolvió el servicio. Con `correcto = false` las imágenes igual vienen: quien llama decide si las usa, reintenta
/// o las deja con aviso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoRender {
    pub correcto: bool,
    pub laminas: Vec<ImagenRenderizada>,
    pub problemas: Vec<ProblemaRender>,
}

/// Por qué no se pudo dibujar. Ninguna variante lleva direcciones ni cabeceras.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorRender {
    /// El servicio sigue ocupado (503) después de los reintentos permitidos.
    #[error("el servicio de render está ocupado")]
    Ocupado,
    /// El servicio no respondió a tiempo (el tiempo máximo o un 504 suyo).
    #[error("el servicio de render no respondió a tiempo")]
    Tiempo,
    /// El pedido no sirve (400): reintentar igual no lo arregla. Trae los motivos que dio el servicio.
    #[error("el servicio de render rechazó el pedido: {}", .0.join("; "))]
    Invalido(Vec<String>),
    /// No hubo conexión o el servicio falló (5xx): se puede reintentar más tarde.
    #[error("el servicio de render no está disponible")]
    NoDisponible,
    /// Respondió algo que no cumple el contrato (JSON roto, PNG inválido, otra cantidad de láminas).
    #[error("la respuesta del servicio de render no cumple el contrato")]
    RespuestaInvalida,
}

/// Dibujar láminas con las plantillas del servicio `render`.
pub trait Render: Send + Sync {
    /// Las láminas del carrusel por plantilla, en 1080x1350.
    fn laminas(
        &self,
        pedido: &PedidoLaminas,
    ) -> impl Future<Output = Result<ResultadoRender, ErrorRender>> + Send;

    /// Las láminas del flyer: la 4:5 del feed y la 9:16 de la historia, según el `aspecto` de cada una.
    fn flyer(
        &self,
        pedido: &PedidoFlyer,
    ) -> impl Future<Output = Result<ResultadoRender, ErrorRender>> + Send;
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_debug_de_una_lamina_dibujada_no_vuelca_el_png() {
        let imagen = ImagenRenderizada {
            numero: 1,
            ancho: 1080,
            alto: 1350,
            png: vec![177; 64],
            correcta: true,
        };
        let volcado = format!(
            "{imagen:?} {:?}",
            ResultadoRender {
                correcto: true,
                laminas: vec![imagen.clone()],
                problemas: Vec::new(),
            }
        );
        assert!(!volcado.contains("177"), "{volcado}");
        assert!(volcado.contains("png: 64"), "{volcado}");
    }
}
