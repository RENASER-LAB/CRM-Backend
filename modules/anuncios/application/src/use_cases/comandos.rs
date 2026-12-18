//! Los comandos de anuncios: registrar una cuenta (`anuncios:manejar`), cambiarla y registrar un Pixel o un texto de una marca
//! (`marcas:manejar`). Validan con el dominio, comprueban que un Pixel nombrado sea un `pixel_meta` de la empresa y guardan con
//! [`GuardarAnuncios`]; responden la vista leída con [`LeerAnuncios`].

use super::error::ErrorAnuncios;
use crate::acceso::decidir;
use crate::ports::{
    CambioCuenta, ConsultaEmpresa, GuardarAnuncios, LeerAnuncios, LeerMarcasVisibles, VistaCuenta,
    VistaRecurso,
};
use anuncios_api::{CuentaAnunciosId, RecursoId};
use anuncios_domain::{NuevaCuenta, NuevoRecurso, nombre_de_cuenta};
use kernel::{Actor, Autor, EmpresaId, ErrorAlmacen, MarcaId, Permiso};
use std::future::Future;

/// Lo que llega para registrar una cuenta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosCuenta {
    pub plataforma: String,
    pub nombre: String,
    pub id_externo: String,
    pub pixel_recurso_id: Option<RecursoId>,
}

/// Lo que llega para cambiar una cuenta (cada `None` queda igual; `pixel: Some(None)` lo quita).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PedidoCambioCuenta {
    pub nombre: Option<String>,
    pub conectada: Option<bool>,
    pub pixel: Option<Option<RecursoId>>,
}

/// Lo que llega para registrar un recurso: en B1, `pixel_meta` (texto = id de Meta, detalle = nombre) o `texto`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoRecurso {
    pub tipo: String,
    pub nombre: String,
    pub texto: String,
    pub detalle: Option<String>,
    pub aprobado: bool,
}

/// Los comandos que ofrece anuncios a su adaptador HTTP.
pub trait ComandosAnuncios: Send + Sync {
    fn crear_cuenta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosCuenta,
    ) -> impl Future<Output = Result<VistaCuenta, ErrorAnuncios>> + Send;

    fn cambiar_cuenta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        pedido: PedidoCambioCuenta,
    ) -> impl Future<Output = Result<VistaCuenta, ErrorAnuncios>> + Send;

    fn crear_recurso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
        pedido: PedidoRecurso,
    ) -> impl Future<Output = Result<VistaRecurso, ErrorAnuncios>> + Send;
}

/// Implementa [`ComandosAnuncios`] sobre sus puertos.
pub struct ServicioComandosAnuncios<G, L, E, M> {
    guardar: G,
    leer: L,
    empresas: E,
    marcas: M,
}

impl<G, L, E, M> ServicioComandosAnuncios<G, L, E, M> {
    pub fn nuevo(guardar: G, leer: L, empresas: E, marcas: M) -> Self {
        Self {
            guardar,
            leer,
            empresas,
            marcas,
        }
    }
}

impl<G: GuardarAnuncios, L: LeerAnuncios, E: ConsultaEmpresa, M: LeerMarcasVisibles>
    ServicioComandosAnuncios<G, L, E, M>
{
    /// El Pixel nombrado tiene que ser un `pixel_meta` de la empresa.
    async fn pixel_valido(&self, empresa: EmpresaId, pixel: Option<RecursoId>) -> Result<(), ErrorAnuncios> {
        match pixel {
            Some(p) if self.leer.pixel(empresa, p).await?.is_none() => Err(ErrorAnuncios::PixelInvalido),
            _ => Ok(()),
        }
    }

    /// La cuenta recién escrita; si no aparece, es una falla interna.
    async fn vista(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> Result<VistaCuenta, ErrorAnuncios> {
        self.leer
            .cuenta(empresa, cuenta)
            .await?
            .ok_or_else(|| ErrorAlmacen::Interno("la cuenta recién guardada no se lee".into()).into())
    }
}

impl<G: GuardarAnuncios, L: LeerAnuncios, E: ConsultaEmpresa, M: LeerMarcasVisibles> ComandosAnuncios
    for ServicioComandosAnuncios<G, L, E, M>
{
    /// Registra la cuenta conectada: `anuncios:manejar`, datos válidos y Pixel de la empresa.
    async fn crear_cuenta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosCuenta,
    ) -> Result<VistaCuenta, ErrorAnuncios> {
        decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::AnunciosManejar,
            true,
            None,
        )
        .await?;
        let cuenta = NuevaCuenta::nueva(&d.plataforma, &d.nombre, &d.id_externo)?;
        self.pixel_valido(empresa, d.pixel_recurso_id).await?;
        let id = self
            .guardar
            .crear_cuenta(&Autor::equipo(actor), empresa, &cuenta, d.pixel_recurso_id)
            .await?;
        self.vista(empresa, id).await
    }

    /// Cambia nombre, estado o Pixel de la cuenta.
    async fn cambiar_cuenta(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        p: PedidoCambioCuenta,
    ) -> Result<VistaCuenta, ErrorAnuncios> {
        decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::AnunciosManejar,
            true,
            None,
        )
        .await?;
        let nombre = p.nombre.as_deref().map(nombre_de_cuenta).transpose()?;
        if let Some(pixel) = p.pixel {
            self.pixel_valido(empresa, pixel).await?;
        }
        let cambio = CambioCuenta {
            nombre,
            conectada: p.conectada,
            pixel: p.pixel,
        };
        self.guardar
            .cambiar_cuenta(&Autor::equipo(actor), empresa, cuenta, &cambio)
            .await?;
        self.vista(empresa, cuenta).await
    }

    /// Registra un Pixel o un texto de una marca que la persona ve (`marcas:manejar`).
    async fn crear_recurso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
        p: PedidoRecurso,
    ) -> Result<VistaRecurso, ErrorAnuncios> {
        decidir(
            &self.empresas,
            &self.marcas,
            actor,
            empresa,
            Permiso::MarcasManejar,
            true,
            Some(marca),
        )
        .await?;
        let recurso = match p.tipo.as_str() {
            "pixel_meta" => NuevoRecurso::pixel(&p.texto, p.detalle.as_deref().unwrap_or(&p.nombre))?,
            "ponente" => NuevoRecurso::ponente(&p.nombre, &p.texto, p.aprobado)?,
            "texto" => NuevoRecurso::texto(&p.nombre, &p.texto, p.aprobado)?,
            _ => {
                return Err(anuncios_domain::ErrorDato {
                    campo: "tipo",
                    motivo: "se admite pixel_meta, ponente o texto",
                }
                .into());
            }
        };
        let id = self
            .guardar
            .crear_recurso(&Autor::equipo(actor), empresa, marca, &recurso)
            .await?;
        self.leer
            .recurso(empresa, id)
            .await?
            .ok_or_else(|| ErrorAlmacen::Interno("el recurso recién guardado no se lee".into()).into())
    }
}
