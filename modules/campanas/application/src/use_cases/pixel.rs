//! El permiso se decide en campañas. Anuncios recibe solo la cuenta, el Pixel y los eventos que comprueban la entrada.
use crate::{
    ConsultaEmpresa, ErrorDeCampanas, EstadoEmpresa, LeerMarcasVisibles, LeerProductos,
    acceso::{Uso, decidir, marca_visible},
};
use kernel::{Actor, CampanaId, EmpresaId, ErrorAlmacen, MarcaId, Permiso};
use std::{future::Future, time::Duration};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct PaginaPixel {
    pub empresa: EmpresaId,
    pub campana: CampanaId,
    pub producto: Uuid,
    pub cuenta: Uuid,
    pub pixel: Option<Uuid>,
    pub version: i32,
    pub aprobada: OffsetDateTime,
    pub entradas: Vec<String>,
}

pub trait GuardarComprobacionPixel: Send + Sync {
    /// Solo páginas aprobadas de campañas no terminadas, una campaña o una página del recorrido periódico.
    fn aprobadas(
        &self,
        empresa: EmpresaId,
        una: Option<CampanaId>,
        despues: Option<CampanaId>,
    ) -> impl Future<Output = Result<Vec<PaginaPixel>, ErrorAlmacen>> + Send;
    /// Confirma el evento si la aprobación sigue vigente y conserva lo que ya comprobó una persona.
    fn comprobar(&self, pagina: &PaginaPixel) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

pub struct ResultadoPixel {
    pub estado: &'static str,
    pub comprobado: bool,
}

pub trait MedicionPixel: Send + Sync {
    /// Devuelve si la etapa de entrada aparece en el historial del Pixel de la página.
    fn medir(
        &self,
        pagina: &PaginaPixel,
        marca_producto: MarcaId,
        espera: Duration,
    ) -> impl Future<Output = Result<ResultadoPixel, ErrorAlmacen>> + Send;
}

pub trait ActualizarPixel: Send + Sync {
    /// Actualiza una campaña visible, con al menos sesenta segundos entre lecturas.
    fn manual(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<ResultadoPixel, ErrorDeCampanas>> + Send;
    /// Recorre las campañas de una empresa activa, compartiendo la espera con los otros servicios.
    fn periodica(
        &self,
        empresa: EmpresaId,
        intervalo: Duration,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
}

pub struct ServicioPixel<P, A, E, M, V> {
    pub paginas: P,
    pub anuncios: A,
    pub empresas: E,
    pub marcas: M,
    pub productos: V,
}

impl<P: GuardarComprobacionPixel, A: MedicionPixel, E, M, V> ServicioPixel<P, A, E, M, V> {
    /// Ambos caminos aplican la misma condición de la segunda comprobación.
    async fn actualizar(
        &self,
        pagina: &PaginaPixel,
        marca_producto: MarcaId,
        espera: Duration,
    ) -> Result<ResultadoPixel, ErrorDeCampanas> {
        let resultado = self.anuncios.medir(pagina, marca_producto, espera).await?;
        if resultado.comprobado {
            self.paginas.comprobar(pagina).await?;
        }
        Ok(resultado)
    }
}

impl<
    P: GuardarComprobacionPixel,
    A: MedicionPixel,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    V: LeerProductos,
> ActualizarPixel for ServicioPixel<P, A, E, M, V>
{
    /// Pide acceso tanto a anuncios como a campañas y verifica la marca del producto antes de llamar a Graph.
    async fn manual(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<ResultadoPixel, ErrorDeCampanas> {
        let visibles = decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::AnunciosVer,
            Uso::Cambio,
        )
        .await?;
        let pagina = self
            .paginas
            .aprobadas(empresa, Some(campana), None)
            .await?
            .pop()
            .ok_or(ErrorDeCampanas::NoExiste)?;
        let marca = marca_visible(&self.productos, &visibles, empresa, pagina.producto).await?;
        self.actualizar(&pagina, marca, Duration::from_secs(60)).await
    }

    /// Consulta las marcas por página y omite los productos ausentes antes de medir cada campaña.
    async fn periodica(&self, empresa: EmpresaId, intervalo: Duration) -> Result<(), ErrorDeCampanas> {
        if self.empresas.estado(empresa).await? != Some(EstadoEmpresa::Activa) {
            return Ok(());
        }
        let mut despues = None;
        loop {
            let paginas = self.paginas.aprobadas(empresa, None, despues).await?;
            if paginas.is_empty() {
                return Ok(());
            }
            let ids: Vec<_> = paginas.iter().map(|p| p.producto).collect();
            let marcas = self.productos.marcas_de(empresa, &ids).await?;
            for pagina in paginas {
                despues = Some(pagina.campana);
                if let Some((_, marca)) = marcas.iter().find(|(id, _)| *id == pagina.producto) {
                    self.actualizar(&pagina, *marca, intervalo / 2).await?;
                }
            }
        }
    }
}
