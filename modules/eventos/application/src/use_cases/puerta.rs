//! Comandos de la puerta: el check-in por código (el del QR o escrito a mano), y marcar o deshacer la llegada de una inscripción.
//! El permiso es `checkin:registrar`. La regla (pasa, debe o ya ingresó; idempotente; una cancelada no pasa) es del dominio; la
//! deuda la dice ventas por [`LeerCobros`] y llega como un dato simple.

use super::acceso::{Entorno, producto_visible};
use super::cargada::{cargar_visible, deuda_de, guardar_cambio};
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    CargarInscripcion, ConsultaEmpresa, GuardarInscripcion, InscripcionCargada, LeerCobros,
    LeerMarcasVisibles, LeerProductos, Reloj,
};
use eventos_api::{InscripcionId, ProductoId};
use eventos_domain::{CodigoEntrada, ResultadoCheckin};
use kernel::{Actor, EmpresaId, Permiso};

/// Lo que devuelve un check-in: qué pasó y la inscripción como quedó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckinHecho {
    pub resultado: ResultadoCheckin,
    /// Lo que debe al llegar, en céntimos (0 si no debe).
    pub deuda_centavos: i64,
    pub inscripcion: InscripcionCargada,
}

/// Los comandos de la puerta.
pub struct ComandosDePuerta<E, M, R, P, C, CI, GI> {
    pub entorno: Entorno<E, M, R>,
    pub productos: P,
    pub cobros: C,
    pub cargar: CI,
    pub guardar: GI,
}

impl<E, M, R, P, C, CI, GI> ComandosDePuerta<E, M, R, P, C, CI, GI>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    C: LeerCobros,
    CI: CargarInscripcion,
    GI: GuardarInscripcion,
{
    /// Lee una entrada en la puerta de un evento. El código se normaliza («tal 1» → `TAL-0001`); uno mal formado o que no existe
    /// en ese evento es «no existe». Si ya había ingresado, dice «ya ingresó» y no cambia nada; si no, registra la llegada y
    /// dice si pasa o debe (pasa y se le cobra ahí). Una inscripción cancelada no pasa.
    pub async fn check_in(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        producto: ProductoId,
        codigo: &str,
    ) -> Result<CheckinHecho, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::CheckinRegistrar, true)
            .await?;
        producto_visible(&self.productos, &marcas, empresa, producto).await?;
        let codigo = CodigoEntrada::leer(codigo).map_err(|_| ErrorDeEventos::NoExiste)?;
        let mut cargada = self
            .cargar
            .por_codigo(empresa, producto, &codigo)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        let (deuda, saldo) =
            deuda_de(&self.cobros, empresa, cargada.pedido_item, self.entorno.ahora()).await?;
        let antes = cargada.inscripcion.clone();
        let resultado = cargada
            .inscripcion
            .registrar_llegada(self.entorno.ahora(), deuda)?;
        if resultado != ResultadoCheckin::YaIngreso {
            guardar_cambio(
                &self.guardar,
                actor,
                empresa,
                cargada.id,
                &antes,
                &cargada.inscripcion,
            )
            .await?;
        }
        Ok(CheckinHecho {
            resultado,
            deuda_centavos: saldo,
            inscripcion: cargada,
        })
    }

    /// Marca la llegada de una inscripción por su id (desde la lista, sin escanear). Como el check-in: idempotente.
    pub async fn marcar_llegada(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<CheckinHecho, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::CheckinRegistrar, true)
            .await?;
        let mut cargada = cargar_visible(&self.cargar, &self.productos, &marcas, empresa, id).await?;
        let (deuda, saldo) =
            deuda_de(&self.cobros, empresa, cargada.pedido_item, self.entorno.ahora()).await?;
        let antes = cargada.inscripcion.clone();
        let resultado = cargada
            .inscripcion
            .registrar_llegada(self.entorno.ahora(), deuda)?;
        if resultado != ResultadoCheckin::YaIngreso {
            guardar_cambio(&self.guardar, actor, empresa, id, &antes, &cargada.inscripcion).await?;
        }
        Ok(CheckinHecho {
            resultado,
            deuda_centavos: saldo,
            inscripcion: cargada,
        })
    }

    /// Deshace una llegada registrada por error. Si no había llegado, no pasa nada.
    pub async fn deshacer_llegada(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::CheckinRegistrar, true)
            .await?;
        let cargada = cargar_visible(&self.cargar, &self.productos, &marcas, empresa, id).await?;
        let mut despues = cargada.inscripcion.clone();
        despues.deshacer_llegada();
        if despues == cargada.inscripcion {
            return Ok(());
        }
        guardar_cambio(&self.guardar, actor, empresa, id, &cargada.inscripcion, &despues).await
    }
}
