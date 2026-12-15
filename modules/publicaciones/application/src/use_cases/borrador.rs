//! El borrador que arma un formato antes de entregarlo: el texto final, los hashtags, las láminas con su imagen en memoria
//! y los avisos. Nada se guarda hasta que `entrega` lo recibe completo, así un trabajo que se detiene a medias no deja una
//! publicación a medias. También arma el texto final con las reglas del dominio. Lo producen `carrusel`, `post` y `flyer`;
//! lo consume `entrega`.

use crate::ports::outbound::AvisoDePublicacion;
use publicaciones_domain::{
    Aviso, Caption, EntradaCaption, Formato, Hashtags, Proporcion, ReglaLaminas, ReglaRed,
    avisar_datos_por_completar, avisar_largo, avisar_promesa_prohibida, limpiar_texto_publico,
};

/// Una lámina lista: su título (si tiene) y su imagen PNG.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct LaminaLista {
    pub titulo: Option<String>,
    pub png: Vec<u8>,
}

impl std::fmt::Debug for LaminaLista {
    /// Muestra el título y el tamaño del PNG, nunca los bytes (así tampoco los muestra el `Debug` de [`Borrador`]).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LaminaLista")
            .field("titulo", &self.titulo)
            .field("png", &self.png.len())
            .finish()
    }
}

/// El pasaje de la biblioteca que sustenta la publicación: al entregarla se marca como usado para no repetirlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FuenteUsada {
    pub fuente_id: String,
    pub fragmento: i32,
}

/// Lo que un formato produce.
#[derive(Debug)]
pub(super) struct Borrador {
    pub formato: Formato,
    pub proporcion: Proporcion,
    pub titulo: String,
    pub texto: String,
    pub hashtags: Hashtags,
    pub laminas: Vec<LaminaLista>,
    pub regla_laminas: ReglaLaminas,
    /// Los avisos para quien aprueba: los del dominio y los de calidad (una lámina que no pasó tras el reintento).
    pub avisos: Vec<AvisoDePublicacion>,
    pub fuente_usada: Option<FuenteUsada>,
}

/// Lo que el modelo escribió para el texto de publicación.
pub(super) struct TextoDelModelo<'a> {
    pub caption: &'a str,
    pub gancho: &'a str,
    pub cta: &'a str,
}

/// Arma el texto final: limpia los códigos internos (`cleanPublic`), junta gancho, cuerpo, CTA y hashtags con
/// [`Caption::armar`] y deja en `avisos` lo que el dominio avisa (caption largo, promesa prohibida, datos por completar,
/// hashtags de menos). No bloquea: la persona que aprueba decide.
pub(super) fn armar_texto(
    modelo: &TextoDelModelo<'_>,
    hashtags: &Hashtags,
    regla: &ReglaRed,
    avisos: &mut Vec<Aviso>,
) -> Caption {
    let caption = limpiar_texto_publico(modelo.caption);
    let gancho = limpiar_texto_publico(modelo.gancho);
    let cta = limpiar_texto_publico(modelo.cta);
    avisos.extend(avisar_largo(&caption, regla));
    avisos.extend(avisar_promesa_prohibida(&[&gancho, &caption]));
    avisos.extend(avisar_datos_por_completar(&[&gancho, &caption, &cta]));
    avisos.extend(hashtags.aviso_de_cantidad(regla.max_hashtags()));
    let texto = Caption::armar(
        &EntradaCaption {
            caption: &caption,
            gancho: Some(&gancho),
            cta: Some(&cta),
            hashtags,
        },
        None,
    );
    if texto.excede(regla)
        && !avisos.contains(&Aviso::CaptionSuperaLimite {
            max: regla.max_caracteres(),
        })
    {
        avisos.push(Aviso::CaptionSuperaLimite {
            max: regla.max_caracteres(),
        });
    }
    texto
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;

    #[test]
    fn el_debug_del_borrador_no_vuelca_los_bytes_de_las_imagenes() {
        let borrador = Borrador {
            formato: Formato::Imagen,
            proporcion: Proporcion::Retrato,
            titulo: "t".into(),
            texto: "x".into(),
            hashtags: Hashtags::default(),
            laminas: vec![LaminaLista {
                titulo: None,
                png: vec![213; 64],
            }],
            regla_laminas: ReglaLaminas::nueva(1, 1).unwrap(),
            avisos: Vec::new(),
            fuente_usada: None,
        };
        let volcado = format!("{borrador:?}");
        assert!(!volcado.contains("213"), "{volcado}");
        assert!(volcado.contains("png: 64"), "{volcado}");
    }
}
