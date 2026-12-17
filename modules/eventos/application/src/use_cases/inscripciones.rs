//! Comandos de la inscripción: inscribir (con su pedido si no es gratis y su cupo, todo o nada), confirmar, cancelar y marcar a
//! quien ya está en el grupo de WhatsApp. El permiso es `inscripciones:manejar`. La regla de cada paso es del dominio
//! (`Inscripcion`); aquí solo se carga, se aplica y se guarda con el estado de antes por [`GuardarInscripcion`].

use super::acceso::{Entorno, producto_visible};
use super::cargada::{cargar_visible, deuda_de, guardar_cambio};
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    CargarInscripcion, ConsultaEmpresa, GuardarInscripcion, InscripcionHecha, LeerCobros, LeerEventos,
    LeerMarcasVisibles, LeerProductos, NuevaInscripcionPedida, Reloj,
};
use eventos_api::{FechaEventoId, InscripcionId, LeadId};
use eventos_domain::{Acompanantes, PrefijoCodigo};
use kernel::{Actor, Autor, ContactoId, EmpresaId, Permiso};
use time::OffsetDateTime;

/// El estado que admite inscripciones: un evento recién creado ya nace así (aclarado 19 de la spec 020).
const ESTADO_A_LA_VENTA: &str = "a_la_venta";

/// Lo que se llena para inscribir a alguien. El pedido y el cobro los decide el precio del producto.
#[derive(Debug, Clone)]
pub struct DatosDeInscripcion {
    pub fecha: FechaEventoId,
    pub contacto: ContactoId,
    /// El lead de seguimiento del que viene (lo manda el receptor de landings); la base exige que sea del mismo contacto.
    pub lead: Option<LeadId>,
    pub acompanantes: i16,
    pub limite_pago: Option<OffsetDateTime>,
}

/// Los comandos de la inscripción.
pub struct ComandosDeInscripciones<E, M, R, P, L, C, CI, GI> {
    pub entorno: Entorno<E, M, R>,
    pub productos: P,
    pub eventos: L,
    pub cobros: C,
    pub cargar: CI,
    pub guardar: GI,
}

impl<E, M, R, P, L, C, CI, GI> ComandosDeInscripciones<E, M, R, P, L, C, CI, GI>
where
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    R: Reloj,
    P: LeerProductos,
    L: LeerEventos,
    C: LeerCobros,
    CI: CargarInscripcion,
    GI: GuardarInscripcion,
{
    /// Inscribe a un contacto a una fecha. La gratuita (precio 0) nace confirmada y sin pedido; la de pago, registrada y con
    /// su pedido. El código lleva el prefijo del nombre del evento (`PrefijoCodigo::del_nombre`). Sin cupo: `SinCupo`, y la
    /// persona puede anotarse en la lista de espera.
    pub async fn inscribir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosDeInscripcion,
    ) -> Result<InscripcionHecha, ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::InscripcionesManejar, true)
            .await?;
        let fecha = self
            .eventos
            .fecha(empresa, datos.fecha)
            .await?
            .ok_or(ErrorDeEventos::NoExiste)?;
        let producto = producto_visible(&self.productos, &marcas, empresa, fecha.producto).await?;
        if producto.estado != ESTADO_A_LA_VENTA {
            return Err(ErrorDeEventos::NoALaVenta);
        }
        let pedida = NuevaInscripcionPedida {
            fecha: fecha.id,
            producto: producto.id,
            contacto: datos.contacto,
            lead: datos.lead,
            prefijo: PrefijoCodigo::del_nombre(&producto.nombre),
            acompanantes: Acompanantes::nuevo(datos.acompanantes)?,
            limite_pago: datos.limite_pago,
            gratuita: producto.precio_centavos == 0,
            moneda: producto.moneda,
            ahora: self.entorno.ahora(),
        };
        Ok(self
            .guardar
            .inscribir(empresa, &Autor::equipo(actor), &pedida)
            .await?)
    }

    /// Confirma la inscripción (el primer pago aprobado, o a mano): solo desde «registrada».
    pub async fn confirmar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::InscripcionesManejar, true)
            .await?;
        let cargada = cargar_visible(&self.cargar, &self.productos, &marcas, empresa, id).await?;
        let mut despues = cargada.inscripcion.clone();
        despues.confirmar()?;
        guardar_cambio(&self.guardar, actor, empresa, id, &cargada.inscripcion, &despues).await
    }

    /// Cancela la inscripción (registrada o confirmada) y libera su cupo.
    pub async fn cancelar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::InscripcionesManejar, true)
            .await?;
        let cargada = cargar_visible(&self.cargar, &self.productos, &marcas, empresa, id).await?;
        let mut despues = cargada.inscripcion.clone();
        despues.cancelar()?;
        guardar_cambio(&self.guardar, actor, empresa, id, &cargada.inscripcion, &despues).await
    }

    /// Anota que la persona ya está en el grupo de WhatsApp: solo si pagó todo (si no, `ConDeuda`). Repetirlo no cambia la hora.
    pub async fn marcar_en_grupo(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<(), ErrorDeEventos> {
        let marcas = self
            .entorno
            .decidir(actor, empresa, Permiso::InscripcionesManejar, true)
            .await?;
        let cargada = cargar_visible(&self.cargar, &self.productos, &marcas, empresa, id).await?;
        let (deuda, _) = deuda_de(&self.cobros, empresa, cargada.pedido_item, self.entorno.ahora()).await?;
        let mut despues = cargada.inscripcion.clone();
        despues.agregar_al_grupo(self.entorno.ahora(), deuda)?;
        if despues == cargada.inscripcion {
            return Ok(());
        }
        guardar_cambio(&self.guardar, actor, empresa, id, &cargada.inscripcion, &despues).await
    }
}
