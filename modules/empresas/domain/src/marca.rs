//! La marca de una empresa (Escuela, Kelin, Paraíso, Consulting…) y sus estados. Se construye solo con datos válidos y
//! cambia por métodos con intención, nunca por setters (ARCH-08). Borrar es archivar: la marca queda y se puede activar.

use crate::valores::{ErrorDato, Nombre};
use kernel::{EmpresaId, MarcaId, Version};
use time::OffsetDateTime;

/// Un dato de la marca que no cumple su regla, con el campo que falla. Lo usan los valores de este archivo; es el mismo
/// [`ErrorDato`] que el resto del dominio.
fn error(campo: &'static str, motivo: &str) -> ErrorDato {
    ErrorDato {
        campo,
        motivo: motivo.to_owned(),
    }
}

/// Nombre corto de la marca para etiquetas y filtros (`Escuela`, `Kelin`): de 1 a 30 caracteres, sin espacios de más ni
/// caracteres de control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NombreCorto(String);

impl NombreCorto {
    pub const MIN: usize = 1;
    pub const MAX: usize = 30;

    /// Valida y limpia: quita espacios al borde y junta los repetidos, como [`Nombre::nuevo`].
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
        if !(Self::MIN..=Self::MAX).contains(&limpio.chars().count()) {
            return Err(error("nombre_corto", "debe tener entre 1 y 30 caracteres"));
        }
        if limpio.chars().any(char::is_control) {
            return Err(error("nombre_corto", "no puede tener caracteres de control"));
        }
        Ok(Self(limpio))
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Color de la marca como `#RRGGBB` (seis dígitos hexadecimales). Se guarda en minúsculas para que `#C8102E` y `#c8102e`
/// sean el mismo color.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorMarca(String);

impl ColorMarca {
    /// Valida la forma `#RRGGBB` y lo pasa a minúsculas. No acepta `#RGB`, nombres de color ni espacios.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let valido =
            texto.len() == 7 && texto.starts_with('#') && texto[1..].chars().all(|c| c.is_ascii_hexdigit());
        if valido {
            Ok(Self(texto.to_ascii_lowercase()))
        } else {
            Err(error("color", "usa el formato #RRGGBB, por ejemplo #c8102e"))
        }
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Hashtag propio de la marca, que el agente pone primero en cada publicación (`#EscuelaRenaser`). Decisión del dueño,
/// 2026-12-15, spec 012. Se guarda con `#`; acepta el texto con o sin él. De 2 a 49 letras, números o `_`, sin espacios:
/// el mismo mínimo que `publicaciones_domain::Hashtag`, para que el de la marca nunca se descarte al publicar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashtagMarca(String);

impl HashtagMarca {
    pub const MIN: usize = 2;
    pub const MAX: usize = 49;

    /// Valida y agrega el `#` si falta. Rechaza espacios, signos y un segundo `#`.
    pub fn nuevo(texto: &str) -> Result<Self, ErrorDato> {
        let cuerpo = texto.trim().strip_prefix('#').unwrap_or(texto.trim());
        let largo = cuerpo.chars().count();
        if !(Self::MIN..=Self::MAX).contains(&largo) {
            return Err(error(
                "hashtag",
                "debe tener entre 2 y 49 caracteres después del #",
            ));
        }
        if !cuerpo.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return Err(error("hashtag", "usa solo letras, números o _, sin espacios"));
        }
        Ok(Self(format!("#{cuerpo}")))
    }

    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Estado de una marca. Archivar no borra nada: los datos quedan y se puede activar de nuevo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoMarca {
    Activa,
    Archivada,
}

impl EstadoMarca {
    /// Nombre del estado tal como se guarda y se muestra.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Activa => "activa",
            Self::Archivada => "archivada",
        }
    }

    /// Lee el estado desde su texto; uno desconocido es un dato inválido.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorDato> {
        match texto {
            "activa" => Ok(Self::Activa),
            "archivada" => Ok(Self::Archivada),
            _ => Err(error("estado", "usa activa o archivada")),
        }
    }
}

/// Lo necesario para crear una marca, ya validado. Nace activa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaMarca {
    pub nombre: Nombre,
    pub nombre_corto: NombreCorto,
    pub color: ColorMarca,
    pub hashtag: Option<HashtagMarca>,
}

impl NuevaMarca {
    /// Valida los datos con sus tipos y devuelve el primer error. El hashtag es opcional.
    pub fn validar(
        nombre: &str,
        nombre_corto: &str,
        color: &str,
        hashtag: Option<&str>,
    ) -> Result<Self, ErrorDato> {
        Ok(Self {
            nombre: Nombre::nuevo(nombre)?,
            nombre_corto: NombreCorto::nuevo(nombre_corto)?,
            color: ColorMarca::nuevo(color)?,
            hashtag: hashtag.map(HashtagMarca::nuevo).transpose()?,
        })
    }
}

/// Lo que se puede editar de una marca; lo que no llega se deja como está. En `hashtag`, `Some(None)` lo quita (es el
/// `null` de la API, como el RUC de la empresa).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CambiosMarca {
    pub nombre: Option<Nombre>,
    pub nombre_corto: Option<NombreCorto>,
    pub color: Option<ColorMarca>,
    pub hashtag: Option<Option<HashtagMarca>>,
}

impl CambiosMarca {
    /// Valida solo lo que llega. `hashtag: Some(None)` lo quita; un texto vacío es inválido. Si no llega nada, es un
    /// error: un cambio vacío no tiene sentido.
    pub fn validar(
        nombre: Option<&str>,
        nombre_corto: Option<&str>,
        color: Option<&str>,
        hashtag: Option<Option<&str>>,
    ) -> Result<Self, ErrorDato> {
        let hashtag = match hashtag {
            None => None,
            Some(None) => Some(None),
            Some(Some(texto)) => Some(Some(HashtagMarca::nuevo(texto)?)),
        };
        let cambios = Self {
            nombre: nombre.map(Nombre::nuevo).transpose()?,
            nombre_corto: nombre_corto.map(NombreCorto::nuevo).transpose()?,
            color: color.map(ColorMarca::nuevo).transpose()?,
            hashtag,
        };
        if cambios == Self::default() {
            return Err(error(
                "cambios",
                "envía al menos nombre, nombre_corto, color o hashtag",
            ));
        }
        Ok(cambios)
    }
}

/// Una marca guardada. Solo se arma desde el almacén con [`Marca::reconstruir`]; su estado cambia con
/// [`Marca::archivar`] y [`Marca::activar`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marca {
    id: MarcaId,
    empresa: EmpresaId,
    nombre: Nombre,
    nombre_corto: NombreCorto,
    color: ColorMarca,
    hashtag: Option<HashtagMarca>,
    estado: EstadoMarca,
    version: Version,
    creado_en: OffsetDateTime,
}

impl Marca {
    /// Arma una marca con datos que ya vienen validados del almacén.
    #[allow(clippy::too_many_arguments)]
    pub fn reconstruir(
        id: MarcaId,
        empresa: EmpresaId,
        nombre: Nombre,
        nombre_corto: NombreCorto,
        color: ColorMarca,
        hashtag: Option<HashtagMarca>,
        estado: EstadoMarca,
        version: Version,
        creado_en: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            empresa,
            nombre,
            nombre_corto,
            color,
            hashtag,
            estado,
            version,
            creado_en,
        }
    }

    /// La marca archivada. Si ya lo estaba, queda igual: repetirlo es seguro. Los casos de uso piden el estado que
    /// resulta y se lo dan al almacén, que sube la versión solo si de verdad cambió.
    #[must_use]
    pub fn archivar(self) -> Self {
        Self {
            estado: EstadoMarca::Archivada,
            ..self
        }
    }

    /// La marca activa de nuevo. Si ya lo estaba, queda igual.
    #[must_use]
    pub fn activar(self) -> Self {
        Self {
            estado: EstadoMarca::Activa,
            ..self
        }
    }

    pub fn id(&self) -> MarcaId {
        self.id
    }
    pub fn empresa(&self) -> EmpresaId {
        self.empresa
    }
    pub fn nombre(&self) -> &Nombre {
        &self.nombre
    }
    pub fn nombre_corto(&self) -> &NombreCorto {
        &self.nombre_corto
    }
    pub fn color(&self) -> &ColorMarca {
        &self.color
    }
    pub fn hashtag(&self) -> Option<&HashtagMarca> {
        self.hashtag.as_ref()
    }
    pub fn estado(&self) -> EstadoMarca {
        self.estado
    }
    pub fn version(&self) -> Version {
        self.version
    }
    pub fn creado_en(&self) -> OffsetDateTime {
        self.creado_en
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    fn marca(estado: EstadoMarca) -> Marca {
        Marca::reconstruir(
            MarcaId::desde(Uuid::from_u128(1)),
            EmpresaId::desde(Uuid::from_u128(2)),
            Nombre::nuevo("Escuela Renaser").unwrap(),
            NombreCorto::nuevo("Escuela").unwrap(),
            ColorMarca::nuevo("#c8102e").unwrap(),
            HashtagMarca::nuevo("#EscuelaRenaser").ok(),
            estado,
            Version(3),
            OffsetDateTime::UNIX_EPOCH,
        )
    }

    #[test]
    fn nombre_corto_se_limpia_y_respeta_su_largo() {
        assert_eq!(NombreCorto::nuevo("  Escuela  ").unwrap().como_texto(), "Escuela");
        assert!(NombreCorto::nuevo("x").is_ok());
        assert!(NombreCorto::nuevo(&"x".repeat(30)).is_ok());
        for malo in ["", "   ", &"x".repeat(31), "Hola\u{7}"] {
            assert_eq!(
                NombreCorto::nuevo(malo).unwrap_err().campo,
                "nombre_corto",
                "{malo:?}"
            );
        }
    }

    #[test]
    fn color_acepta_solo_rrggbb_y_lo_pasa_a_minusculas() {
        assert_eq!(ColorMarca::nuevo("#C8102E").unwrap().como_texto(), "#c8102e");
        for malo in [
            "c8102e", "#c8102", "#c8102e0", "#fff", "#gg0000", " #c8102e", "red", "#c8102é", "",
        ] {
            assert_eq!(ColorMarca::nuevo(malo).unwrap_err().campo, "color", "{malo:?}");
        }
    }

    #[test]
    fn nueva_marca_devuelve_el_campo_que_falla() {
        assert!(NuevaMarca::validar("Kelin", "Kelin", "#112233", None).is_ok());
        let campo = |n, c, col, h| NuevaMarca::validar(n, c, col, h).unwrap_err().campo;
        assert_eq!(campo("K", "Kelin", "#112233", None), "nombre");
        assert_eq!(campo("Kelin", "", "#112233", None), "nombre_corto");
        assert_eq!(campo("Kelin", "Kelin", "azul", None), "color");
        assert_eq!(campo("Kelin", "Kelin", "#112233", Some("Kelin Merma")), "hashtag");
    }

    #[test]
    fn cambios_vacios_se_rechazan_y_solo_se_validan_los_que_llegan() {
        assert_eq!(
            CambiosMarca::validar(None, None, None, None).unwrap_err().campo,
            "cambios"
        );
        let c = CambiosMarca::validar(None, None, Some("#000000"), None).unwrap();
        assert!(c.nombre.is_none() && c.nombre_corto.is_none() && c.color.is_some());
        assert_eq!(
            CambiosMarca::validar(Some("Kelin"), None, Some("malo"), None)
                .unwrap_err()
                .campo,
            "color"
        );
    }

    #[test]
    fn hashtag_lleva_numeral_y_solo_letras_numeros_o_guion_bajo() {
        assert_eq!(
            HashtagMarca::nuevo("EscuelaRenaser").unwrap().como_texto(),
            "#EscuelaRenaser"
        );
        assert_eq!(
            HashtagMarca::nuevo(" #Año_2026 ").unwrap().como_texto(),
            "#Año_2026"
        );
        assert!(HashtagMarca::nuevo(&"a".repeat(49)).is_ok());
        for malo in [
            "",
            "#",
            "#a",
            "Kelin Merma",
            "##Kelin",
            "#Kelin!",
            &"a".repeat(50),
        ] {
            assert_eq!(
                HashtagMarca::nuevo(malo).unwrap_err().campo,
                "hashtag",
                "{malo:?}"
            );
        }
    }

    #[test]
    fn cambiar_hashtag_con_null_lo_quita_y_vacio_o_malo_falla() {
        let quitar = CambiosMarca::validar(None, None, None, Some(None)).unwrap();
        assert_eq!(quitar.hashtag, Some(None));
        let poner = CambiosMarca::validar(None, None, None, Some(Some("KelinMerma"))).unwrap();
        assert_eq!(poner.hashtag, Some(HashtagMarca::nuevo("#KelinMerma").ok()));
        for malo in ["", "con espacio"] {
            let campo = CambiosMarca::validar(None, None, None, Some(Some(malo)))
                .unwrap_err()
                .campo;
            assert_eq!(campo, "hashtag", "{malo:?}");
        }
    }

    #[test]
    fn estado_desconocido_es_dato_invalido() {
        assert!(EstadoMarca::desde_texto("borrada").is_err());
        assert!(EstadoMarca::desde_texto("Activa").is_err());
        assert_eq!(
            EstadoMarca::desde_texto("archivada").unwrap(),
            EstadoMarca::Archivada
        );
        assert_eq!(EstadoMarca::Activa.como_texto(), "activa");
    }

    #[test]
    fn archivar_y_activar_cambian_solo_el_estado_y_repetirlos_es_seguro() {
        let archivada = marca(EstadoMarca::Activa).archivar();
        assert_eq!(archivada.estado(), EstadoMarca::Archivada);
        assert_eq!(archivada.clone().archivar(), archivada);
        let activa = archivada.clone().activar();
        assert_eq!(activa.estado(), EstadoMarca::Activa);
        assert_eq!(activa.clone().activar(), activa);
        // Lo demás queda como estaba.
        assert_eq!(activa, marca(EstadoMarca::Activa));
        assert_eq!(archivada.version(), Version(3));
    }
}
