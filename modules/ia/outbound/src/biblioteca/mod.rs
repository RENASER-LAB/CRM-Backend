//! La biblioteca de fuentes en PostgreSQL (migración 0002): leer buscando con texto completo (`lectura`) y marcar un
//! fragmento como usado (`escritura`), cada lado en su archivo (CQRS ligero). `apps/api` los une en `ServicioBiblioteca`.

mod escritura;
mod lectura;

pub use escritura::EscrituraBibliotecaPg;
pub use lectura::LecturaBibliotecaPg;
