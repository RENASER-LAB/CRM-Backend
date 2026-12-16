//! Dominio de archivos: qué se puede guardar ([`TipoMime`], tope de bytes), cómo se identifica el contenido ([`Huella`]) y
//! el archivo ya guardado ([`Archivo`]). No conoce HTTP, base, disco ni runtime (ARCH-01), y no calcula la huella: la
//! recibe ya calculada (ARCH-05; la calcula el adaptador de PostgreSQL).

mod archivo;
mod valores;

pub use archivo::{Archivo, ArchivoId, DatosArchivo, NuevoArchivo};
pub use valores::{ErrorDato, Huella, TipoMime};
