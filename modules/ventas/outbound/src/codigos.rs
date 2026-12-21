//! El código secreto y la dirección de una página de pago nueva (spec 029). Va en su propio archivo porque usa el azar de v4: la regla
//! «todo id es v7» (architecture-tests) lo exceptúa por archivo, con su motivo.

use crate::filas::corrupto;
use kernel::ErrorAlmacen;
use uuid::Uuid;
use ventas_application::ports::outbound::NuevaPaginaDePago;
use ventas_domain::CodigoDePago;

/// Las páginas de pago del frontend: su dirección es `<url_app>/pagar/<código>`.
#[derive(Debug, Clone)]
pub struct PaginasDelFrontend {
    url_app: String,
}

impl PaginasDelFrontend {
    /// Arma las direcciones con la del frontend, sin barra final (`CRM_URL_APP`).
    pub fn nuevas(url_app: &str) -> Self {
        Self {
            url_app: url_app.to_owned(),
        }
    }
}

impl NuevaPaginaDePago for PaginasDelFrontend {
    /// Dos `Uuid::new_v4` juntos: 64 hexadecimales con 244 bits del generador del sistema, como los tokens de invitación. Es un
    /// secreto, no un id: por eso no es v7, que lleva la hora.
    fn codigo(&self) -> Result<CodigoDePago, ErrorAlmacen> {
        let texto = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        CodigoDePago::desde_texto(&texto).ok_or_else(|| corrupto("el código de pago generado"))
    }

    /// La ruta pública del frontend.
    fn direccion(&self, codigo: &CodigoDePago) -> String {
        format!("{}/pagar/{}", self.url_app, codigo.como_texto())
    }
}

#[cfg(test)]
mod pruebas {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn cada_codigo_es_distinto_y_va_en_la_direccion_de_nuestra_pagina() {
        let p = PaginasDelFrontend::nuevas("https://crm.example");
        let (a, b) = (p.codigo().unwrap(), p.codigo().unwrap());
        assert_ne!(a, b);
        assert_eq!(
            p.direccion(&a),
            format!("https://crm.example/pagar/{}", a.como_texto())
        );
    }
}
