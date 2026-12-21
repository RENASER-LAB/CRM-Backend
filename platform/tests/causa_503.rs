//! Una falla pasajera de la base sale como 503 sin su detalle, así que su causa tiene que quedar en las trazas (issue #70). Va
//! en su propio binario de pruebas, como `trazas.rs`: `tracing` guarda por proceso qué trazas están activas.
#![allow(clippy::unwrap_used)]

use kernel::ErrorAlmacen;
use plataforma::bd::error_almacen;
use std::io::Write;
use std::sync::{Arc, Mutex};

/// Destino de trazas en memoria, para leer lo que se registró.
#[derive(Clone, Default)]
struct Registro(Arc<Mutex<Vec<u8>>>);

impl Write for Registro {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Traduce el error con [`error_almacen`] y devuelve el resultado junto con lo que quedó en las trazas.
fn traducir(e: sqlx::Error) -> (ErrorAlmacen, String) {
    let registro = Registro::default();
    let destino = registro.clone();
    let suscriptor = tracing_subscriber::fmt()
        .with_writer(move || destino.clone())
        .with_ansi(false)
        .finish();
    let error = tracing::subscriber::with_default(suscriptor, || {
        tracing::callsite::rebuild_interest_cache();
        error_almacen(e)
    });
    let texto = String::from_utf8(registro.0.lock().unwrap().clone()).unwrap();
    (error, texto)
}

#[test]
fn la_falla_pasajera_deja_su_causa_y_la_interna_no_se_anota_dos_veces() {
    let sin_conexion = sqlx::Error::PoolTimedOut;
    let causa = sin_conexion.to_string();
    let (error, texto) = traducir(sin_conexion);
    assert_eq!(error, ErrorAlmacen::NoDisponible);
    assert!(texto.contains("WARN") && texto.contains(&causa), "{texto:?}");

    let (error, texto) = traducir(sqlx::Error::Io(std::io::Error::other("conexión cortada")));
    assert_eq!(error, ErrorAlmacen::NoDisponible);
    assert!(texto.contains("conexión cortada"), "{texto:?}");

    // Lo interno lo anota quien arma la respuesta 500 (`ErrorHttp`), con su detalle: aquí no se repite.
    let (error, texto) = traducir(sqlx::Error::RowNotFound);
    assert!(matches!(error, ErrorAlmacen::Interno(_)), "{error:?}");
    assert_eq!(texto, "");
}
