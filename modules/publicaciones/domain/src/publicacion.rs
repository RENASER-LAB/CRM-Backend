//! La publicación que arma el agente: formato, texto, hashtags y láminas, desde borrador hasta «por aprobar».
//! Cambia solo por métodos con intención (ARCH-08). El agente no aprueba ni descarta: no existe ese método
//! (requisito 8 de la spec 012). No lleva ids ni hora: los pone el adaptador de salida (ARCH-05). Une [`Formato`],
//! [`Estado`], [`Hashtags`] y [`Laminas`].

use crate::error::ErrorPublicacion;
use crate::formato::{Estado, Formato, Proporcion};
use crate::hashtags::Hashtags;
use crate::laminas::{Laminas, ReglaLaminas};

/// Una publicación del agente. Si existe, sus láminas están numeradas 1..N y su título y texto no están vacíos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publicacion {
    formato: Formato,
    proporcion: Proporcion,
    titulo: String,
    texto: String,
    hashtags: Hashtags,
    laminas: Laminas,
    estado: Estado,
}

/// Recorta y exige que no quede vacío.
fn no_vacio(campo: &'static str, valor: &str) -> Result<String, ErrorPublicacion> {
    let limpio = valor.trim();
    if limpio.is_empty() {
        Err(ErrorPublicacion::dato(campo, "no puede estar vacío"))
    } else {
        Ok(limpio.to_owned())
    }
}

impl Publicacion {
    /// Crea una publicación en borrador. Comprueba que el título y el texto no estén vacíos y que la cantidad de
    /// láminas entre en la `regla` del formato, que llega de la configuración de la marca. Los hashtags y las láminas
    /// ya vienen validados por [`crate::normalizar_hashtags`] y [`Laminas::nuevas`].
    pub fn nueva_borrador(
        formato: Formato,
        proporcion: Proporcion,
        titulo: &str,
        texto: &str,
        hashtags: Hashtags,
        laminas: Laminas,
        regla: &ReglaLaminas,
    ) -> Result<Self, ErrorPublicacion> {
        laminas.cumple(regla)?;
        Ok(Self {
            formato,
            proporcion,
            titulo: no_vacio("titulo", titulo)?,
            texto: no_vacio("texto", texto)?,
            hashtags,
            laminas,
            estado: Estado::Borrador,
        })
    }

    /// Arma una publicación con datos que ya salieron del almacén, en el estado en que estaba. Sin comprobaciones:
    /// lo guardado ya pasó por [`Publicacion::nueva_borrador`].
    pub fn reconstruir(
        formato: Formato,
        proporcion: Proporcion,
        titulo: String,
        texto: String,
        hashtags: Hashtags,
        laminas: Laminas,
        estado: Estado,
    ) -> Self {
        Self {
            formato,
            proporcion,
            titulo,
            texto,
            hashtags,
            laminas,
            estado,
        }
    }

    /// Deja la publicación por aprobar (`Borrador → PorAprobar`, [`Estado::tras_el_agente`]). Falla si no está en
    /// borrador o si alguna lámina todavía no tiene su imagen: Coordinación no recibe piezas a medio hacer.
    pub fn enviar_a_aprobacion(self) -> Result<Self, ErrorPublicacion> {
        let estado = self.estado.tras_el_agente()?;
        if let Some(orden) = self.laminas.primera_sin_archivo() {
            return Err(ErrorPublicacion::LaminaSinArchivo { orden });
        }
        Ok(Self { estado, ..self })
    }

    pub fn formato(&self) -> Formato {
        self.formato
    }
    pub fn proporcion(&self) -> Proporcion {
        self.proporcion
    }
    pub fn titulo(&self) -> &str {
        &self.titulo
    }
    pub fn texto(&self) -> &str {
        &self.texto
    }
    pub fn hashtags(&self) -> &Hashtags {
        &self.hashtags
    }
    pub fn laminas(&self) -> &Laminas {
        &self.laminas
    }
    pub fn estado(&self) -> Estado {
        self.estado
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hashtags::normalizar_hashtags;
    use crate::laminas::Lamina;
    use crate::red::{Plataforma, ReglaRed};

    fn laminas(con_archivo: &[bool]) -> Laminas {
        let l = con_archivo
            .iter()
            .zip(1u16..)
            .map(|(listo, orden)| {
                let l = Lamina::nueva(orden, Some("Cómo fijar tu precio")).unwrap();
                if *listo { l.con_archivo() } else { l }
            })
            .collect();
        Laminas::nuevas(l).unwrap()
    }

    fn tags() -> Hashtags {
        let regla = ReglaRed::nueva(Plataforma::Instagram, 5, 2200).unwrap();
        normalizar_hashtags(Some("#EscuelaRenaser"), &["#Precios"], &regla)
    }

    fn borrador(con_archivo: &[bool]) -> Result<Publicacion, ErrorPublicacion> {
        Publicacion::nueva_borrador(
            Formato::Carrusel,
            Proporcion::Retrato,
            "Cómo fijar tu precio",
            "Tu precio dice quién eres.",
            tags(),
            laminas(con_archivo),
            &ReglaLaminas::nueva(3, 10).unwrap(),
        )
    }

    #[test]
    fn nace_en_borrador_con_sus_datos() {
        let p = borrador(&[false, false, false]).unwrap();
        assert_eq!(p.estado(), Estado::Borrador);
        assert_eq!(p.formato(), Formato::Carrusel);
        assert_eq!(p.laminas().len(), 3);
        assert_eq!(p.hashtags().len(), 2);
    }

    #[test]
    fn titulo_y_texto_vacios_se_rechazan() {
        let vacio = |titulo: &str, texto: &str| {
            Publicacion::nueva_borrador(
                Formato::Imagen,
                Proporcion::Cuadrada,
                titulo,
                texto,
                tags(),
                laminas(&[false]),
                &ReglaLaminas::nueva(1, 1).unwrap(),
            )
        };
        assert!(vacio("Precio", "Texto").is_ok());
        assert_eq!(
            vacio("   ", "Texto").unwrap_err(),
            ErrorPublicacion::dato("titulo", "no puede estar vacío")
        );
        assert!(vacio("Precio", "").is_err());
    }

    #[test]
    fn la_cantidad_de_laminas_debe_entrar_en_la_regla_del_formato() {
        assert_eq!(
            borrador(&[false, false]).unwrap_err(),
            ErrorPublicacion::CantidadDeLaminas {
                minimo: 3,
                maximo: 10,
                llegaron: 2
            }
        );
    }

    #[test]
    fn con_todas_las_imagenes_pasa_a_por_aprobar() {
        let p = borrador(&[true, true, true])
            .unwrap()
            .enviar_a_aprobacion()
            .unwrap();
        assert_eq!(p.estado(), Estado::PorAprobar);
    }

    #[test]
    fn con_una_lamina_sin_imagen_no_pasa_a_por_aprobar() {
        assert_eq!(
            borrador(&[true, false, true])
                .unwrap()
                .enviar_a_aprobacion()
                .unwrap_err(),
            ErrorPublicacion::LaminaSinArchivo { orden: 2 }
        );
    }

    #[test]
    fn por_aprobar_no_se_puede_enviar_otra_vez_ni_el_agente_aprueba() {
        let enviada = borrador(&[true, true, true])
            .unwrap()
            .enviar_a_aprobacion()
            .unwrap();
        assert!(matches!(
            enviada.enviar_a_aprobacion(),
            Err(ErrorPublicacion::TransicionNoPermitida { .. })
        ));
        let aprobada = Publicacion::reconstruir(
            Formato::Carrusel,
            Proporcion::Retrato,
            "Precio".into(),
            "Texto".into(),
            tags(),
            laminas(&[true, true, true]),
            Estado::Aprobada,
        );
        assert!(aprobada.enviar_a_aprobacion().is_err());
    }
}
