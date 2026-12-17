//! El archivo: lo que se quiere guardar ([`NuevoArchivo`]) y el archivo ya guardado ([`Archivo`]).

use crate::valores::{ErrorDato, Huella, TipoMime, error};
use kernel::EmpresaId;
use uuid::Uuid;

/// Id de un archivo. Lo genera la base con `uuidv7()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArchivoId(Uuid);

impl ArchivoId {
    /// Envuelve un `Uuid` que ya existe.
    pub const fn desde(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Devuelve el `Uuid` de adentro.
    pub const fn valor(self) -> Uuid {
        self.0
    }
}

/// Un archivo por guardar, con sus datos válidos: el tipo permitido y un tamaño entre 1 byte y el tope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevoArchivo {
    tipo: TipoMime,
    bytes: u64,
    subido_por: Option<Uuid>,
}

impl NuevoArchivo {
    /// Valida el tipo con [`TipoMime::desde_texto`] y que `bytes` (el tamaño del contenido) esté entre 1 y `max_bytes`.
    /// El tope no está en el dominio: lo decide quien configura el servicio y llega por parámetro. `subido_por` es el id
    /// de la persona (`usuarios.usuarios`) que sube el archivo, si se sabe; la base exige que exista (issue #46).
    pub fn validar(
        tipo_mime: &str,
        bytes: usize,
        max_bytes: u64,
        subido_por: Option<Uuid>,
    ) -> Result<Self, ErrorDato> {
        let tipo = TipoMime::desde_texto(tipo_mime)?;
        let bytes = u64::try_from(bytes).unwrap_or(u64::MAX);
        if bytes == 0 {
            return Err(error("bytes", "el archivo está vacío"));
        }
        if bytes > max_bytes {
            return Err(error("bytes", "el archivo pasa el tamaño máximo permitido"));
        }
        Ok(Self {
            tipo,
            bytes,
            subido_por,
        })
    }

    /// El tipo del contenido.
    pub const fn tipo(&self) -> TipoMime {
        self.tipo
    }

    /// Cuántos bytes tiene.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// El id de la persona (`usuarios.usuarios`) que lo sube, si se sabe.
    pub const fn subido_por(&self) -> Option<Uuid> {
        self.subido_por
    }
}

/// Los textos y números de un archivo guardado tal como salen de la base, todavía sin validar.
#[derive(Debug, Clone, Copy)]
pub struct DatosArchivo<'a> {
    pub ruta: &'a str,
    pub tipo_mime: &'a str,
    pub bytes: i64,
    pub huella: &'a str,
    pub subido_por: Option<Uuid>,
}

/// Un archivo ya guardado en una empresa. Solo se crea con [`Archivo::cargar`], que vuelve a validar lo que trae la base;
/// no tiene métodos que lo cambien (un archivo no se edita ni se borra).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Archivo {
    id: ArchivoId,
    empresa: EmpresaId,
    ruta: String,
    tipo: TipoMime,
    bytes: u64,
    huella: Huella,
    subido_por: Option<Uuid>,
}

impl Archivo {
    /// Arma el archivo desde lo que guardó la base: revalida el tipo ([`TipoMime::desde_texto`]), la huella
    /// ([`Huella::desde_texto`]), que la ruta no esté vacía y que el tamaño sea positivo.
    pub fn cargar(id: ArchivoId, empresa: EmpresaId, datos: &DatosArchivo<'_>) -> Result<Self, ErrorDato> {
        let bytes = u64::try_from(datos.bytes)
            .ok()
            .filter(|b| *b > 0)
            .ok_or_else(|| error("bytes", "el tamaño guardado no es positivo"))?;
        if datos.ruta.is_empty() {
            return Err(error("ruta", "la ruta guardada está vacía"));
        }
        Ok(Self {
            id,
            empresa,
            ruta: datos.ruta.to_owned(),
            tipo: TipoMime::desde_texto(datos.tipo_mime)?,
            bytes,
            huella: Huella::desde_texto(datos.huella)?,
            subido_por: datos.subido_por,
        })
    }

    /// El id del archivo.
    pub const fn id(&self) -> ArchivoId {
        self.id
    }

    /// La empresa dueña.
    pub const fn empresa(&self) -> EmpresaId {
        self.empresa
    }

    /// La clave con que el almacén guarda los bytes.
    pub fn ruta(&self) -> &str {
        &self.ruta
    }

    /// El tipo del contenido.
    pub const fn tipo(&self) -> TipoMime {
        self.tipo
    }

    /// Cuántos bytes tiene.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// La huella SHA-256 del contenido.
    pub fn huella(&self) -> &Huella {
        &self.huella
    }

    /// El id de la persona (`usuarios.usuarios`) que lo subió, si se sabe.
    pub const fn subido_por(&self) -> Option<Uuid> {
        self.subido_por
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const TOPE: u64 = 1_000;

    #[test]
    fn un_archivo_de_tipo_permitido_y_tamano_valido_se_acepta() {
        let quien = Some(Uuid::from_u128(7));
        let n = NuevoArchivo::validar("image/png", 10, TOPE, quien).unwrap();
        assert_eq!((n.tipo(), n.bytes(), n.subido_por()), (TipoMime::Png, 10, quien));
        assert!(NuevoArchivo::validar("video/mp4", 1, TOPE, None).is_ok());
        assert!(
            NuevoArchivo::validar("video/mp4", 1_000, TOPE, None).is_ok(),
            "justo en el tope"
        );
    }

    #[test]
    fn un_tipo_no_permitido_se_rechaza() {
        let e = NuevoArchivo::validar("application/pdf", 10, TOPE, None).unwrap_err();
        assert_eq!(e.campo, "tipo_mime");
    }

    #[test]
    fn un_archivo_vacio_se_rechaza() {
        assert_eq!(
            NuevoArchivo::validar("image/png", 0, TOPE, None)
                .unwrap_err()
                .campo,
            "bytes"
        );
    }

    #[test]
    fn un_archivo_mas_grande_que_el_tope_se_rechaza_y_el_tope_lo_pone_quien_llama() {
        assert_eq!(
            NuevoArchivo::validar("image/png", 1_001, TOPE, None)
                .unwrap_err()
                .campo,
            "bytes"
        );
        assert!(NuevoArchivo::validar("image/png", 1_001, 2_000, None).is_ok());
    }

    fn datos<'a>(huella: &'a str) -> DatosArchivo<'a> {
        DatosArchivo {
            ruta: "e/h",
            tipo_mime: "image/webp",
            bytes: 5,
            huella,
            subido_por: None,
        }
    }

    #[test]
    fn un_archivo_guardado_se_carga_con_sus_datos() {
        let h = "b".repeat(64);
        let a = Archivo::cargar(
            ArchivoId::desde(Uuid::from_u128(1)),
            EmpresaId::desde(Uuid::from_u128(2)),
            &datos(&h),
        )
        .unwrap();
        assert_eq!(
            (a.tipo(), a.bytes(), a.huella().como_texto(), a.ruta()),
            (TipoMime::Webp, 5, h.as_str(), "e/h")
        );
    }

    #[test]
    fn un_dato_roto_en_la_base_no_se_carga() {
        let h = "b".repeat(64);
        let id = ArchivoId::desde(Uuid::from_u128(1));
        let empresa = EmpresaId::desde(Uuid::from_u128(2));
        let casos = [
            (
                DatosArchivo {
                    huella: "corta",
                    ..datos(&h)
                },
                "huella",
            ),
            (
                DatosArchivo {
                    tipo_mime: "image/gif",
                    ..datos(&h)
                },
                "tipo_mime",
            ),
            (
                DatosArchivo {
                    bytes: 0,
                    ..datos(&h)
                },
                "bytes",
            ),
            (
                DatosArchivo {
                    bytes: -3,
                    ..datos(&h)
                },
                "bytes",
            ),
            (
                DatosArchivo {
                    ruta: "",
                    ..datos(&h)
                },
                "ruta",
            ),
        ];
        for (d, campo) in casos {
            assert_eq!(Archivo::cargar(id, empresa, &d).unwrap_err().campo, campo);
        }
    }
}
