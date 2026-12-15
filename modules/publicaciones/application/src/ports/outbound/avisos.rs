//! Un aviso de una publicación: algo que el agente dejó dicho para quien aprueba (una lámina que no pasó el control de
//! calidad, un caption más largo que el tope de la red, una cita sin verificar…). Se guarda junto con la publicación y se
//! ve al abrirla. No bloquea nada: la persona decide. Lo escribe el arnés (con `GuardarPublicacion`) y lo lee la vista
//! (`LeerPublicaciones`); lo implementan `publicaciones-outbound` (tabla `publicacion_avisos`) y los dobles de prueba.

/// Un aviso con un código estable (para filtrarlos o contarlos), su texto en palabras y, si es de una lámina, cuál.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoDePublicacion {
    /// En minúsculas con guion bajo, por ejemplo `control_de_calidad` o `caption_supera_limite`.
    pub codigo: String,
    pub mensaje: String,
    /// El orden (desde 1) de la lámina a la que se refiere; vacío si es de toda la publicación.
    pub lamina: Option<u16>,
}
