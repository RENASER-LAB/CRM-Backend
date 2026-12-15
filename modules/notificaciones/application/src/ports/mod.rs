//! Puertos: lo que el caso de uso ofrece (`inbound`) y lo que necesita (`outbound`). Este módulo no tiene lado de
//! consultas: nada lee la cola por HTTP.

pub mod inbound;
pub mod outbound;
