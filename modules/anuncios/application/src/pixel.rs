//! Lecturas manuales y periódicas del mismo Pixel. Solo se espera al proveedor fuera de la base.
use crate::{ConsultaEmpresa, ErrorAnuncios, LeerAnuncios, LeerMarcasVisibles, acceso::decidir};
use anuncios_api::{
    CuentaAnunciosId, DestinoMeta, EstadoPixel, LeerDestinoMeta, MedirPixel, PedidoPixel, RecursoId,
};
use kernel::{Actor, EmpresaId, ErrorAlmacen, Permiso};
use std::{future::Future, time::Duration};

/// La reserva vence en microsegundos Unix. El rango de Graph se expresa en segundos Unix.
#[derive(Debug)]
pub struct ReservaPixel {
    pub empresa: EmpresaId,
    pub pixel: RecursoId,
    pub vence_us: i64,
    pub desde: i64,
    pub hasta: i64,
}

#[derive(Debug)]
pub struct Conteo {
    pub evento: String,
    pub hora: i64,
    pub conteo: i64,
}

pub struct Lectura {
    pub dato: Conteo,
    pub leido_en: i64,
}

#[derive(Clone)]
pub struct PixelDisponible {
    pub id_meta: String,
    pub nombre: String,
}

pub struct CuentaMeta {
    pub empresa: EmpresaId,
    pub cuenta: CuentaAnunciosId,
    pub id_externo: String,
    pub secreto_ref: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FalloPixel {
    NoDisponible,
    SinAcceso,
    RespuestaInvalida,
}

impl FalloPixel {
    /// Solo este vocabulario llega a la auditoría al cerrar una reserva.
    pub fn motivo(self) -> &'static str {
        match self {
            Self::NoDisponible => "no_disponible",
            Self::SinAcceso => "sin_acceso",
            Self::RespuestaInvalida => "respuesta_invalida",
        }
    }
}

pub trait GuardarPixel: Send + Sync {
    /// Descarta la lectura si el Pixel está ocupado o ya se actualizó dentro de la espera.
    fn reservar(
        &self,
        empresa: EmpresaId,
        pixel: RecursoId,
        espera: Duration,
    ) -> impl Future<Output = Result<Option<ReservaPixel>, ErrorAlmacen>> + Send;
    /// Confirma el lote y su auditoría solo si la reserva sigue vigente.
    fn cerrar(
        &self,
        reserva: &ReservaPixel,
        resultado: Result<Vec<Conteo>, FalloPixel>,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

pub trait Estadisticas: Send + Sync {
    /// Lee el rango de la reserva usando la referencia de la integración.
    fn contar(
        &self,
        destino: &DestinoMeta,
        reserva: &ReservaPixel,
    ) -> impl Future<Output = Result<Vec<Conteo>, FalloPixel>> + Send;
    /// Consulta los Pixels que se pueden registrar en la cuenta.
    fn lista(
        &self,
        cuenta: &CuentaMeta,
    ) -> impl Future<Output = Result<Vec<PixelDisponible>, FalloPixel>> + Send;
}

/// La cuenta con su credencial vigente. Aparte del historial porque la credencial es de integraciones.
pub trait LeerCuentaMeta: Send + Sync {
    /// Cuenta para descubrir Pixels, incluso cuando todavía no se eligió el predeterminado.
    fn integrada(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> impl Future<Output = Result<Option<CuentaMeta>, ErrorAlmacen>> + Send;
}

pub trait HistorialPixel: Send + Sync {
    /// Lee los conteos recientes del Pixel.
    fn historial(
        &self,
        empresa: EmpresaId,
        pixel: RecursoId,
    ) -> impl Future<Output = Result<Vec<Lectura>, ErrorAlmacen>> + Send;
    /// Busca una entrada de la página aprobada en el historial confirmado.
    fn entro(
        &self,
        pedido: &PedidoPixel,
        pixel: RecursoId,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
}

pub trait ConsultasPixel: Send + Sync {
    /// Devuelve la última semana del Pixel asignado a la cuenta.
    fn lecturas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> impl Future<Output = Result<Vec<Lectura>, ErrorAnuncios>> + Send;
    /// Muestra los Pixels disponibles para registrar.
    fn disponibles(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> impl Future<Output = Result<Vec<PixelDisponible>, ErrorAnuncios>> + Send;
}

pub struct ServicioPixeles<L, D, G, S, E, M> {
    pub repo: L,
    /// Resuelve la cuenta y su credencial de Meta.
    pub destinos: D,
    pub guardar: G,
    pub graph: S,
    pub empresas: E,
    pub marcas: M,
}

impl<L: HistorialPixel, D: LeerDestinoMeta, G: GuardarPixel, S: Estadisticas, E: Send + Sync, M: Send + Sync>
    MedirPixel for ServicioPixeles<L, D, G, S, E, M>
{
    /// Antes de reservar o consultar el historial, exige un Pixel compartido o de la marca del producto.
    async fn medir(&self, pedido: PedidoPixel) -> Result<(EstadoPixel, bool), ErrorAlmacen> {
        let Some(destino) = self
            .destinos
            .destino_meta(pedido.empresa, pedido.cuenta, pedido.pixel)
            .await?
        else {
            return Ok((EstadoPixel::SinIntegracion, false));
        };
        if destino.marca.is_some_and(|marca| marca != pedido.marca_producto) {
            return Ok((EstadoPixel::SinIntegracion, false));
        }
        let mut estado = EstadoPixel::Omitido;
        if let Some(reserva) = self
            .guardar
            .reservar(pedido.empresa, destino.pixel, pedido.espera)
            .await?
        {
            let lote = self.graph.contar(&destino, &reserva).await;
            let exito = lote.is_ok();
            if self.guardar.cerrar(&reserva, lote).await? {
                estado = if exito {
                    EstadoPixel::Actualizado
                } else {
                    EstadoPixel::Fallo
                };
            }
        }
        let entro = !pedido.entradas.is_empty() && self.repo.entro(&pedido, destino.pixel).await?;
        Ok((estado, entro))
    }
}

impl<
    L: LeerAnuncios + HistorialPixel,
    D: LeerCuentaMeta,
    G: GuardarPixel,
    S: Estadisticas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
> ConsultasPixel for ServicioPixeles<L, D, G, S, E, M>
{
    /// Primero autoriza la cuenta, luego restringe la lectura a la marca del Pixel.
    async fn lecturas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> Result<Vec<Lectura>, ErrorAnuncios> {
        decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::AnunciosVer,
            false,
            None,
        )
        .await?;
        let id = self
            .repo
            .cuenta(empresa, cuenta)
            .await?
            .and_then(|c| c.pixel_recurso_id)
            .ok_or(ErrorAnuncios::NoExiste)?;
        let pixel = self
            .repo
            .pixel(empresa, id)
            .await?
            .ok_or(ErrorAnuncios::NoExiste)?;
        if pixel.marca.is_some() {
            decidir(
                &self.empresas,
                &self.marcas,
                actor,
                empresa,
                Permiso::AnunciosVer,
                false,
                pixel.marca,
            )
            .await?;
        }
        Ok(self.repo.historial(empresa, id).await?)
    }

    /// El registro requiere permisos incluso si la lista sigue en caché.
    async fn disponibles(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> Result<Vec<PixelDisponible>, ErrorAnuncios> {
        for permiso in [Permiso::AnunciosVer, Permiso::AnunciosManejar] {
            decidir(&self.empresas, &self.marcas, actor, empresa, permiso, true, None).await?;
        }
        let cuenta = self
            .destinos
            .integrada(empresa, cuenta)
            .await?
            .ok_or(ErrorAnuncios::NoExiste)?;
        self.graph
            .lista(&cuenta)
            .await
            .map_err(|_| ErrorAlmacen::NoDisponible.into())
    }
}
