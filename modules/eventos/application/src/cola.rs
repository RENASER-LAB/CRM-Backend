//! La cola de la lista de espera para mostrarla: cada persona con su posición (1 es el siguiente) y, si tiene una oferta
//! vigente, hasta cuándo vale. El orden es el del dominio (`orden_de_cola`): primero quienes nunca tuvieron oferta y después
//! quienes la dejaron vencer. La usan las consultas de la lista de espera.

use crate::ports::outbound::EsperaLeida;
use crate::vista::EsperaVista;
use eventos_domain::{ErrorEventos, EsperaDeCupo, Oferta, orden_de_cola};
use time::OffsetDateTime;

/// Arma la lista de espera con posiciones: primero la cola en orden y después los que tienen oferta vigente (por cuándo se les
/// ofreció). Los contactos se suman luego. Una oferta guardada con plazo inválido es un error.
pub fn ordenar_cola(
    filas: Vec<EsperaLeida>,
    ahora: OffsetDateTime,
) -> Result<Vec<EsperaVista>, ErrorEventos> {
    let mut entidades = Vec::with_capacity(filas.len());
    for f in &filas {
        let oferta = match (f.ofrecido_en, f.ofrecido_hasta) {
            (Some(en), Some(hasta)) => Some(Oferta::restaurar(en, hasta)?),
            _ => None,
        };
        entidades.push(EsperaDeCupo::restaurar(f.contacto, f.desde, oferta));
    }
    let cola = orden_de_cola(&entidades, ahora);
    let mut vistas: Vec<(bool, Option<OffsetDateTime>, EsperaVista)> = Vec::with_capacity(filas.len());
    for (i, f) in filas.into_iter().enumerate() {
        let posicion = cola
            .iter()
            .position(|&c| c == i)
            .and_then(|p| u32::try_from(p + 1).ok());
        let oferta_hasta = entidades
            .get(i)
            .filter(|e| e.tiene_oferta_vigente(ahora))
            .and_then(|e| e.oferta())
            .map(|o| o.hasta());
        let ofrecida = f.ofrecido_en;
        vistas.push((
            posicion.is_none(),
            ofrecida,
            EsperaVista {
                id: f.id,
                fecha: f.fecha,
                contacto_id: f.contacto,
                contacto: None,
                desde: f.desde,
                posicion,
                oferta_hasta,
            },
        ));
    }
    vistas.sort_by_key(|(sin_posicion, ofrecida, v)| (*sin_posicion, v.posicion, *ofrecida));
    Ok(vistas.into_iter().map(|(_, _, v)| v).collect())
}
