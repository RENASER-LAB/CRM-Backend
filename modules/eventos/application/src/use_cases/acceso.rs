//! Lo que comparten comandos y consultas para decidir el acceso: el estado de la empresa, el permiso del actor y las marcas
//! que ve. La marca de un evento es la de su producto, que viene de ventas.

use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles, LeerProductos, ProductoLeido, Reloj,
};
use eventos_api::ProductoId;
use kernel::{Acceso, Actor, EmpresaId, MarcasVisibles, Permiso, UsuarioId};
use time::OffsetDateTime;

/// Lo que todo caso de uso necesita para decidir: la empresa, las marcas y la hora.
pub struct Entorno<E, M, R> {
    pub empresas: E,
    pub marcas: M,
    pub reloj: R,
}

impl<E: ConsultaEmpresa, M: LeerMarcasVisibles, R: Reloj> Entorno<E, M, R> {
    /// La hora de ahora, para pasársela al dominio como dato (ARCH-05).
    pub fn ahora(&self) -> OffsetDateTime {
        self.reloj.ahora()
    }

    /// Como [`Entorno::decidir`] pero basta con tener UNO de los permisos (las vistas de pagos las ven quien valida pagos o quien
    /// maneja eventos). Si no tiene ninguno, la negación que se anota es la del primero.
    pub async fn decidir_alguno(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        permisos: &[Permiso],
    ) -> Result<MarcasVisibles, ErrorDeEventos> {
        for permiso in permisos.iter().skip(1) {
            if actor.puede(empresa, *permiso, true) == Acceso::Permitido {
                return self.decidir(actor, empresa, *permiso, false).await;
            }
        }
        let primero = permisos.first().copied().ok_or(ErrorDeEventos::SinPermiso)?;
        self.decidir(actor, empresa, primero, false).await
    }

    /// Decide si el actor puede hacer lo que pide `permiso` en la empresa y devuelve las marcas que ve. Quien no ve la
    /// empresa (ajena, o empresa o membresía suspendida) recibe «no existe»; un miembro sin el permiso, «sin permiso». Cada
    /// negación queda en las trazas con [`Acceso::registrar`]. `escribe` es `true` en los comandos: una empresa suspendida se
    /// puede leer, pero no cambiar.
    pub async fn decidir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        permiso: Permiso,
        escribe: bool,
    ) -> Result<MarcasVisibles, ErrorDeEventos> {
        let estado = self
            .empresas
            .estado(empresa)
            .await?
            .ok_or(ErrorDeEventos::EmpresaNoExiste)?;
        let activa = estado == EstadoEmpresa::Activa;
        match actor
            .puede(empresa, permiso, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => return Err(ErrorDeEventos::EmpresaNoExiste),
            Acceso::SinPermiso => return Err(ErrorDeEventos::SinPermiso),
            Acceso::Permitido if escribe && !activa => return Err(ErrorDeEventos::EmpresaSuspendida),
            Acceso::Permitido => {}
        }
        match MarcasVisibles::de_actor(actor, empresa) {
            Ok(marcas) => Ok(marcas),
            Err(usuario) => Ok(self.marcas.marcas_visibles(empresa, usuario).await?),
        }
    }
}

/// La persona del actor si es miembro activo de la empresa; `None` si no lo es (un admin de plataforma sin membresía). Se usa
/// como responsable del producto y creador del pedido, que apuntan a una membresía: así nunca apuntan a una que no existe. Igual
/// que `persona_del_equipo` de ventas.
pub(super) fn persona_del_equipo(actor: &Actor, empresa: EmpresaId) -> Option<UsuarioId> {
    let es_miembro = actor.membresias.iter().any(|m| m.empresa == empresa && m.activa);
    actor.usuario.filter(|_| es_miembro)
}

/// El producto de un evento, que tiene que existir y ser de una marca que la persona ve (si no, «no existe»: no se revela que
/// está). Lo usan todos los casos de uso que reciben un evento.
pub(super) async fn producto_visible(
    productos: &impl LeerProductos,
    marcas: &MarcasVisibles,
    empresa: EmpresaId,
    producto: ProductoId,
) -> Result<ProductoLeido, ErrorDeEventos> {
    productos
        .de_ids(empresa, &[producto])
        .await?
        .into_iter()
        .find(|p| p.id == producto && marcas.permite(p.marca))
        .ok_or(ErrorDeEventos::NoExiste)
}
