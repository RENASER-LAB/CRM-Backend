//! Cómo se arman los servicios de eventos sobre la misma «base» de mentira: un entorno y un servicio por área.

use super::Memoria;
use eventos_application::{
    ComandosDeEspera, ComandosDeEventos, ComandosDeInscripciones, ComandosDePuerta, ComandosDeRecordatorios,
    ConsultasDeEventos, Entorno,
};

pub type Ent = Entorno<Memoria, Memoria, Memoria>;

/// El entorno de los servicios: todo sobre la misma «base».
pub fn entorno(m: &Memoria) -> Ent {
    Entorno {
        empresas: m.clone(),
        marcas: m.clone(),
        reloj: m.clone(),
    }
}

pub fn eventos_cmd(
    m: &Memoria,
) -> ComandosDeEventos<Memoria, Memoria, Memoria, Memoria, Memoria, Memoria, Memoria, Memoria> {
    ComandosDeEventos {
        entorno: entorno(m),
        productos: m.clone(),
        plantillas: m.clone(),
        eventos: m.clone(),
        recordatorios: m.clone(),
        guardar: m.clone(),
    }
}

pub fn inscripciones_cmd(
    m: &Memoria,
) -> ComandosDeInscripciones<Memoria, Memoria, Memoria, Memoria, Memoria, Memoria, Memoria, Memoria> {
    ComandosDeInscripciones {
        entorno: entorno(m),
        productos: m.clone(),
        eventos: m.clone(),
        cobros: m.clone(),
        cargar: m.clone(),
        guardar: m.clone(),
    }
}

pub fn puerta_cmd(
    m: &Memoria,
) -> ComandosDePuerta<Memoria, Memoria, Memoria, Memoria, Memoria, Memoria, Memoria> {
    ComandosDePuerta {
        entorno: entorno(m),
        productos: m.clone(),
        cobros: m.clone(),
        cargar: m.clone(),
        guardar: m.clone(),
    }
}

pub fn espera_cmd(m: &Memoria) -> ComandosDeEspera<Memoria, Memoria, Memoria, Memoria, Memoria, Memoria> {
    ComandosDeEspera {
        entorno: entorno(m),
        productos: m.clone(),
        eventos: m.clone(),
        guardar: m.clone(),
    }
}

pub fn recordatorios_cmd(
    m: &Memoria,
) -> ComandosDeRecordatorios<Memoria, Memoria, Memoria, Memoria, Memoria, Memoria, Memoria> {
    ComandosDeRecordatorios {
        entorno: entorno(m),
        productos: m.clone(),
        recordatorios: m.clone(),
        inscripciones: m.clone(),
        guardar: m.clone(),
    }
}

pub fn consultas(
    m: &Memoria,
) -> ConsultasDeEventos<
    Memoria,
    Memoria,
    Memoria,
    Memoria,
    Memoria,
    Memoria,
    Memoria,
    Memoria,
    Memoria,
    Memoria,
> {
    ConsultasDeEventos {
        entorno: entorno(m),
        productos: m.clone(),
        eventos: m.clone(),
        inscritos: m.clone(),
        espera: m.clone(),
        contactos: m.clone(),
        cobros: m.clone(),
        compras: m.clone(),
    }
}
