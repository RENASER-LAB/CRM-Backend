//! La conversión entre el estado de entrega de la API pública ([`Entrega`]) y el del dominio ([`EstadoEntrega`]). Vive aquí, en
//! el único crate que ve a los dos (la API y el dominio no se conocen), y la usan el servicio de la cola de salida, el adaptador de la cola
//! de salida y quien convierta el texto de una confirmación: así no hay tres copias.

use conversaciones_api::Entrega;
use conversaciones_domain::EstadoEntrega;

/// Pasa el estado de la entrega de la API pública al del dominio.
pub const fn al_dominio(e: Entrega) -> EstadoEntrega {
    match e {
        Entrega::Enviado => EstadoEntrega::Enviado,
        Entrega::Entregado => EstadoEntrega::Entregado,
        Entrega::Leido => EstadoEntrega::Leido,
        Entrega::Fallido => EstadoEntrega::Fallido,
    }
}

/// Pasa el estado de la entrega del dominio al de la API pública.
pub const fn a_la_api(e: EstadoEntrega) -> Entrega {
    match e {
        EstadoEntrega::Enviado => Entrega::Enviado,
        EstadoEntrega::Entregado => Entrega::Entregado,
        EstadoEntrega::Leido => Entrega::Leido,
        EstadoEntrega::Fallido => Entrega::Fallido,
    }
}

/// El texto con que la API HTTP nombra ese estado (el mismo que guarda la base): [`al_dominio`] y su código.
pub const fn codigo_de_entrega(e: Entrega) -> &'static str {
    al_dominio(e).codigo()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_conversion_va_y_vuelve_y_el_codigo_es_el_del_dominio() {
        for e in [
            Entrega::Enviado,
            Entrega::Entregado,
            Entrega::Leido,
            Entrega::Fallido,
        ] {
            assert_eq!(a_la_api(al_dominio(e)), e);
        }
        assert_eq!(codigo_de_entrega(Entrega::Leido), "leido");
        assert_eq!(codigo_de_entrega(Entrega::Fallido), "fallido");
    }
}
