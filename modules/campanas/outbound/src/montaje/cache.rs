//! Resultados de ZIP ya autorizados y aprobados. Una edición nueva no coincide con la clave de la anterior.
use campanas_application::ErrorArchivo;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Se cuentan tanto los originales y las claves como los cuerpos servidos. El segundo tope limita los metadatos.
pub(super) static CACHE: Cache = Cache::nueva(64 * 1024 * 1024, 128);

struct Recurso {
    ruta: Box<str>,
    cuerpo: Arc<[u8]>,
}

struct Pagina {
    zip: Box<[u8]>,
    montaje: Box<str>,
    recursos: VecDeque<Recurso>,
}

impl Pagina {
    /// El código público y toda la configuración están en el montaje. Una coincidencia exige además el ZIP idéntico.
    fn coincide(&self, bytes: &[u8], montaje: &str) -> bool {
        self.montaje.as_ref() == montaje && self.zip.as_ref() == bytes
    }

    /// Las rutas de una aprobación comparten la copia del ZIP y la configuración.
    fn peso(&self) -> usize {
        self.zip.len()
            + self.montaje.len()
            + self
                .recursos
                .iter()
                .map(|r| r.ruta.len() + r.cuerpo.len())
                .sum::<usize>()
    }
}

pub(super) struct Cache {
    bytes: usize,
    entradas: usize,
    paginas: Mutex<VecDeque<Pagina>>,
}

impl Cache {
    /// Usa presupuestos pequeños en las pruebas para forzar expulsiones con pocos datos.
    const fn nueva(bytes: usize, entradas: usize) -> Self {
        Self {
            bytes,
            entradas,
            paginas: Mutex::new(VecDeque::new()),
        }
    }

    /// La copia de respuesta y la descompresión ocurren fuera del candado. Los errores nunca se guardan.
    pub(super) fn servir(
        &self,
        zip: Vec<u8>,
        montaje: String,
        ruta: String,
        leer: impl FnOnce(&[u8], &str) -> Result<Vec<u8>, ErrorArchivo>,
    ) -> Result<Vec<u8>, ErrorArchivo> {
        let acierto = self.paginas.lock().ok().and_then(|paginas| {
            let pagina = paginas.iter().find(|p| p.coincide(&zip, &montaje))?;
            pagina
                .recursos
                .iter()
                .find(|r| r.ruta.as_ref() == ruta)
                .map(|r| Arc::clone(&r.cuerpo))
        });
        if let Some(datos) = acierto {
            return Ok(datos.to_vec());
        }
        let datos = leer(&zip, &ruta)?;
        if zip.len() + montaje.len() + ruta.len() + datos.len() <= self.bytes {
            self.guardar(zip, montaje, ruta, Arc::from(datos.as_slice()));
        }
        Ok(datos)
    }

    /// Expulsa primero las aprobaciones más antiguas y luego, si hace falta, los recursos más antiguos de la última.
    fn guardar(&self, zip: Vec<u8>, montaje: String, ruta: String, cuerpo: Arc<[u8]>) {
        let Ok(mut paginas) = self.paginas.lock() else {
            return;
        };
        let anterior = paginas.iter().position(|p| p.coincide(&zip, &montaje));
        let mut pagina = anterior
            .and_then(|i| paginas.remove(i))
            .unwrap_or_else(|| Pagina {
                zip: zip.into_boxed_slice(),
                montaje: montaje.into_boxed_str(),
                recursos: VecDeque::new(),
            });
        // Dos lecturas simultáneas del mismo recurso solo ocupan una plaza.
        if !pagina.recursos.iter().any(|r| r.ruta.as_ref() == ruta) {
            pagina.recursos.push_back(Recurso {
                ruta: ruta.into_boxed_str(),
                cuerpo,
            });
        }
        while pagina.peso() > self.bytes || pagina.recursos.len() > self.entradas {
            pagina.recursos.pop_front();
        }
        paginas.push_back(pagina);
        while paginas.iter().map(Pagina::peso).sum::<usize>() > self.bytes
            || paginas.iter().map(|p| p.recursos.len()).sum::<usize>() > self.entradas
        {
            paginas.pop_front();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    use std::cell::Cell;

    /// Seguridad: misma ruta con otra aprobación o un ZIP distinto jamás da un acierto. Un error tampoco se reutiliza.
    #[test]
    fn distingue_archivo_aprobacion_y_ruta() {
        let cache = Cache::nueva(64, 8);
        let lecturas = Cell::new(0);
        let pedir = |zip: u8, m: &str, r: &str| {
            cache
                .servir(vec![zip], m.to_owned(), r.to_owned(), |_, _| {
                    lecturas.set(lecturas.get() + 1);
                    Ok(vec![lecturas.get()])
                })
                .unwrap()
        };
        assert_eq!(pedir(1, "A", "index"), [1]);
        assert_eq!(pedir(1, "A", "index"), [1]);
        assert_eq!(pedir(1, "B", "index"), [2]);
        assert_eq!(pedir(2, "A", "index"), [3]);
        assert_eq!(pedir(1, "A", "img"), [4]);
        assert_eq!(pedir(1, "A", "img"), [4]);
        assert!(
            cache
                .servir(vec![1], "A".into(), "otra".into(), |_, _| Err(
                    ErrorArchivo::Invalido("ensayo".into())
                ))
                .is_err()
        );
        assert_eq!(pedir(1, "A", "otra"), [5]);
    }

    /// El ZIP y el montaje cuentan una sola vez. Los cuerpos grandes se sirven sin desplazar a los pequeños.
    #[test]
    fn acota_bytes_y_cantidad_de_respuestas() {
        let cache = Cache::nueva(8, 2);
        let pedir = |zip: u8, r: &str, n: usize, valor: u8| {
            cache
                .servir(vec![zip], "A".into(), r.to_owned(), |_, _| Ok(vec![valor; n]))
                .unwrap()
        };
        assert_eq!(pedir(1, "x", 1, 1), [1]);
        assert_eq!(pedir(1, "y", 1, 2), [2]);
        assert_eq!(pedir(1, "z", 1, 3), [3]);
        assert_eq!(pedir(1, "x", 1, 4), [4]);
        assert_eq!(pedir(1, "w", 7, 5), [5; 7]);
        assert_eq!(pedir(1, "x", 1, 6), [4]);
        assert_eq!(pedir(2, "x", 2, 7), [7; 2]);
        assert_eq!(pedir(1, "x", 1, 8), [8]);
        let paginas = cache.paginas.lock().unwrap();
        assert!(paginas.iter().map(Pagina::peso).sum::<usize>() <= 8);
        assert!(paginas.iter().map(|p| p.recursos.len()).sum::<usize>() <= 2);
    }
}
