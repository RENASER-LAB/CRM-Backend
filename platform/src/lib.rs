//! Infraestructura que comparten todos los módulos: configuración, trazas, base de datos, errores HTTP, capas de
//! resiliencia y apagado. No conoce a ningún módulo de negocio (`arquitectura.md`, sección 2).

pub mod auditoria;
pub mod bd;
pub mod cliente_http;
pub mod config;
pub mod http;
pub mod telemetria;
