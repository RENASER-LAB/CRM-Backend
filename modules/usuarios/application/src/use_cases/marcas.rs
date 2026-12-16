//! Asignar marcas a una persona (spec 019, lado de los comandos): comprueba el permiso `marcas:manejar`, valida con el
//! dominio y con las marcas de la empresa, y guarda por el puerto de escritura, que anota la auditoría en la misma
//! transacción. Lo que lee (`ver_marcas` y `marcas_visibles`) está en `consultas.rs`.

use super::acceso::exigir_manejar;
use super::error::ErrorUsuarios;
use crate::ports::inbound::ComandosMarcasDePersona;
use crate::ports::outbound::{ConsultaEmpresa, ConsultaMarcasDeEmpresa, GuardarMarcasDePersona};
use kernel::{Actor, Autor, EmpresaId, MarcaId, Permiso, UsuarioId};
use std::collections::HashSet;
use usuarios_domain::{ErrorDato, marcas_pedidas};

/// El error de una marca que no se puede asignar: no es de la empresa o está archivada. No repite lo que mandaron. Lo usan
/// el caso de uso y la traducción del rechazo de la base (`ErrorGuardar::MarcaNoExiste`).
pub(super) fn marca_no_valida() -> ErrorDato {
    ErrorDato {
        campo: "marcas",
        motivo: "hay una marca que no existe en la empresa o está archivada".into(),
    }
}

/// Asignar marcas: genérico sobre el almacén de escritura, la consulta a empresas (estado) y la consulta a sus marcas (DIP).
pub struct ServicioComandosMarcasDePersona<A, E, M> {
    almacen: A,
    empresas: E,
    marcas: M,
}

impl<A, E, M> ServicioComandosMarcasDePersona<A, E, M> {
    /// Arma el servicio con su almacén, el estado de la empresa y las marcas de la empresa.
    pub fn nuevo(almacen: A, empresas: E, marcas: M) -> Self {
        Self {
            almacen,
            empresas,
            marcas,
        }
    }
}

impl<A, E, M> ComandosMarcasDePersona for ServicioComandosMarcasDePersona<A, E, M>
where
    A: GuardarMarcasDePersona,
    E: ConsultaEmpresa,
    M: ConsultaMarcasDeEmpresa,
{
    /// Primero el permiso `marcas:manejar` ([`exigir_manejar`]), después los datos ([`marcas_pedidas`], sin repetir y con
    /// tope) y que todas sean marcas activas de la empresa ([`ConsultaMarcasDeEmpresa::activas`], que no se llama si
    /// no se pide ninguna: es quitar las restricciones). Al final [`GuardarMarcasDePersona::reemplazar_marcas`], que
    /// reemplaza el conjunto y deja la auditoría; repetir el mismo `PUT` no cambia ni anota nada.
    async fn asignar_marcas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        marcas: Vec<MarcaId>,
    ) -> Result<Vec<MarcaId>, ErrorUsuarios> {
        exigir_manejar(&self.empresas, actor, empresa, Permiso::MarcasManejar).await?;
        let pedidas = marcas_pedidas(&marcas)?;
        if !pedidas.is_empty() {
            let activas: HashSet<MarcaId> = self.marcas.activas(empresa).await?.into_iter().collect();
            if pedidas.iter().any(|m| !activas.contains(m)) {
                return Err(marca_no_valida().into());
            }
        }
        Ok(self
            .almacen
            .reemplazar_marcas(&Autor::equipo(actor), empresa, usuario, &pedidas)
            .await?)
    }
}
