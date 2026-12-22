//! Adaptadores de salida de las marcas en PostgreSQL, uno por lado: `escritura` para los comandos y `lectura` para las
//! consultas (los archivos se llaman así para que `architecture-tests` vigile que `lectura` no escriba). `filas` es la
//! fila de la tabla que comparten los dos.

mod auditoria;
mod escritura;
mod filas;
mod lectura;

pub use escritura::EscrituraMarcasPg;
pub use lectura::LecturaMarcasPg;
