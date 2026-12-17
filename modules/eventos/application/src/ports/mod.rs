//! Puertos de eventos: de salida (lo que el caso de uso necesita) y de entrada (lo que el adaptador HTTP puede pedir, sin nombrar
//! los puertos de salida; los implementan los servicios de `use_cases`).

pub mod inbound;
pub mod outbound;
