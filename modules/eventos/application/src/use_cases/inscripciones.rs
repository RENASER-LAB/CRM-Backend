//! Comandos de la inscripción: inscribir (con su pedido si no es gratis y su cupo, todo o nada), cancelar y marcar a quien ya
//! está en el grupo de WhatsApp. No hay confirmación a mano: se confirma con el primer pago aprobado (enganche de ventas) o al
//! nacer si es gratis (aclarado 23). El permiso es `inscripciones:manejar`. La regla de cada paso es del dominio
//! (`Inscripcion`); aquí solo se carga, se aplica y se guarda con el estado de antes por [`GuardarInscripcion`].

use super::acceso::{Entorno, persona_del_equipo, producto_visible};
use super::cargada::{cargar_visible, deuda_de, guardar_cambio};
use super::error::ErrorDeEventos;
use crate::ports::outbound::{
    CargarInscripcion, ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarInscripcion, InscripcionHecha,
    LeerCobros, LeerEventos, LeerMarcasVisibles, LeerProductos, NuevaInscripcionPedida, ProductoLeido, Reloj,
};
use eventos_api::{
    FechaEventoId, InscribirDesdeLanding, InscripcionId, LeadId, RegistroDeEvento, ResultadoDeInscripcion,
};
use eventos_domain::{Acompanantes, ErrorEventos, PrefijoCodigo};
use kernel::{Actor, Autor, ContactoId, EmpresaId, ErrorAlmacen, Permiso, UsuarioId};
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

impl DatosDeInscripcion {
    /// Equipo y landing usan la misma moneda, precio y regla de acompañantes al pedir la reserva.
    fn pedida(
        &self,
        producto: &ProductoLeido,
        ahora: OffsetDateTime,
        creado_por: Option<UsuarioId>,
    ) -> Result<NuevaInscripcionPedida, ErrorEventos> {
        Ok(NuevaInscripcionPedida {
            fecha: self.fecha,
            producto: producto.id,
            contacto: self.contacto,
            lead: self.lead,
            prefijo: PrefijoCodigo::del_nombre(&producto.nombre),
            acompanantes: Acompanantes::nuevo(self.acompanantes)?,
            limite_pago: self.limite_pago,
            gratuita: producto.precio_centavos == 0,
            moneda: producto.moneda,
            ahora,
            creado_por,
        })
    }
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
        let pedida = datos.pedida(
            &producto,
            self.entorno.ahora(),
            persona_del_equipo(actor, empresa),
        )?;
        Ok(self
            .guardar
            .inscribir(empresa, &Autor::equipo(actor), &pedida)
            .await?)
    }

    /// Cancela la inscripción (registrada o confirmada) y libera su cupo. A quien ya llegó no (`YaIngreso`), tampoco si su llegada se
    /// marcó mientras se cancelaba: el puerto compara con lo leído, así que gana una sola, y al perder se vuelve a leer para decirlo.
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
        let guardado =
            guardar_cambio(&self.guardar, actor, empresa, id, &cargada.inscripcion, &despues).await;
        if guardado == Err(ErrorDeEventos::Conflicto) {
            let mut ahora = cargar_visible(&self.cargar, &self.productos, &marcas, empresa, id)
                .await?
                .inscripcion;
            if ahora.cancelar() == Err(ErrorEventos::YaIngreso) {
                return Err(ErrorEventos::YaIngreso.into());
            }
        }
        guardado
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

impl<E, M, R, P, L, C, CI, GI> InscribirDesdeLanding for ComandosDeInscripciones<E, M, R, P, L, C, CI, GI>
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
    /// Solo admite una fecha futura de la marca y producto de la campaña. GuardarInscripcion decide el cupo bajo bloqueo.
    async fn inscribir_desde_landing(
        &self,
        r: RegistroDeEvento,
    ) -> Result<ResultadoDeInscripcion, ErrorAlmacen> {
        if self.entorno.empresas.estado(r.empresa).await? != Some(EstadoEmpresa::Activa) {
            return Ok(ResultadoDeInscripcion::Cerrada);
        }
        let Some(fecha) = self.eventos.fecha(r.empresa, r.fecha).await? else {
            return Ok(ResultadoDeInscripcion::Cerrada);
        };
        let ahora = self.entorno.ahora();
        if fecha.producto != r.producto || fecha.inicia_en <= ahora {
            return Ok(ResultadoDeInscripcion::Cerrada);
        }
        let Some(producto) = self
            .productos
            .de_ids(r.empresa, &[r.producto])
            .await?
            .into_iter()
            .find(|p| p.id == r.producto && p.marca == r.marca && p.estado == ESTADO_A_LA_VENTA)
        else {
            return Ok(ResultadoDeInscripcion::Cerrada);
        };
        let datos = DatosDeInscripcion {
            fecha: r.fecha,
            contacto: r.contacto,
            lead: Some(r.lead),
            acompanantes: 0,
            limite_pago: None,
        };
        let pedida = datos
            .pedida(&producto, ahora, None)
            .map_err(|e| ErrorAlmacen::Interno(e.to_string()))?;
        match self
            .guardar
            .inscribir(r.empresa, &Autor::sistema(), &pedida)
            .await
        {
            Ok(_) => Ok(ResultadoDeInscripcion::Inscrita {
                evento: producto.nombre,
                fecha: fecha.inicia_en.to_string(),
                sede: fecha.lugar.unwrap_or(fecha.modalidad),
            }),
            Err(ErrorGuardar::SinCupo) => Ok(ResultadoDeInscripcion::SinCupo),
            Err(ErrorGuardar::NoExiste | ErrorGuardar::YaInscrito | ErrorGuardar::DatoInvalido(_)) => {
                Ok(ResultadoDeInscripcion::Cerrada)
            }
            Err(ErrorGuardar::Almacen(e)) => Err(e),
            Err(ErrorGuardar::Conflicto | ErrorGuardar::YaEnEspera) => Err(ErrorAlmacen::NoDisponible),
        }
    }
}
