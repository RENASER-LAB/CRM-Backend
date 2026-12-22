//! Las consultas de publicaciones: comprueban el permiso `publicaciones:ver` del actor ([`Permiso::PublicacionesVer`], con
//! [`kernel::Actor::puede`]) y leen vistas por el puerto de lectura, sin pasar por el dominio de escritura (CQRS ligero, §8 de
//! `arquitectura.md`). No usan puertos ni tipos de escritura (lo vigila `architecture-tests`). Implementan
//! [`ConsultasPublicaciones`] y [`ConsultasPedidos`] (cómo va el trabajo que produce una publicación), que usa el adaptador HTTP.

use super::marcas_del_actor::marcas_del_actor;
use crate::ports::inbound::{ConsultasPedidos, ConsultasPublicaciones, ErrorConsultas, FiltroPublicaciones};
use crate::ports::outbound::{
    CursorPublicaciones, EstadoDeEmpresa, LeerMarcasVisibles, LeerPedidos, LeerPublicaciones, PedidoVista,
    PublicacionId, PublicacionVista, ResumenPublicacion,
};
use kernel::{Acceso, Actor, EmpresaId, Pagina, Permiso};
use publicaciones_domain::{ErrorPublicacion, Estado};
use uuid::Uuid;

/// Para leer: la empresa existe y el actor tiene `publicaciones:ver` en ella. Quien no es de la empresa la ve como
/// inexistente; quien lo es pero su rol no tiene el permiso, sin permiso. Anota las negaciones con [`Acceso::registrar`]. Lo usan las
/// consultas de publicaciones, las de pedidos (ver cómo va un pedido es lo mismo que ver publicaciones) y la de imágenes.
pub(super) async fn para_leer<E: EstadoDeEmpresa>(
    empresas: &E,
    actor: &Actor,
    empresa: EmpresaId,
) -> Result<(), ErrorConsultas> {
    let activa = empresas
        .esta_activa(empresa)
        .await?
        .ok_or(ErrorConsultas::Oculto)?;
    match actor
        .puede(empresa, Permiso::PublicacionesVer, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Permitido => Ok(()),
        Acceso::SinPermiso => Err(ErrorConsultas::SinPermiso),
        Acceso::Oculto => Err(ErrorConsultas::Oculto),
    }
}

/// Las consultas, genéricas sobre el almacén de lectura, sobre quien sabe si la empresa está activa y sobre quien sabe qué
/// marcas ve cada persona (DIP): en producción PostgreSQL y los módulos de empresas y usuarios; en pruebas, dobles en memoria.
pub struct ServicioConsultasPublicaciones<L, E, V> {
    lectura: L,
    empresas: E,
    visibles: V,
}

impl<L, E, V> ServicioConsultasPublicaciones<L, E, V>
where
    L: LeerPublicaciones,
    E: EstadoDeEmpresa,
    V: LeerMarcasVisibles,
{
    /// Arma las consultas con su lectura, el estado de la empresa y las marcas que ve cada persona.
    pub fn nuevo(lectura: L, empresas: E, visibles: V) -> Self {
        Self {
            lectura,
            empresas,
            visibles,
        }
    }
}

/// Un parámetro que el dominio no acepta, como error de la consulta.
fn invalido(e: ErrorPublicacion) -> ErrorConsultas {
    match e {
        ErrorPublicacion::Dato { campo, motivo } => ErrorConsultas::Invalido { campo, motivo },
        otro => ErrorConsultas::Invalido {
            campo: "consulta",
            motivo: otro.to_string(),
        },
    }
}

impl<L, E, V> ConsultasPublicaciones for ServicioConsultasPublicaciones<L, E, V>
where
    L: LeerPublicaciones,
    E: EstadoDeEmpresa,
    V: LeerMarcasVisibles,
{
    /// La publicación con [`LeerPublicaciones::ver`], si el actor puede verlas; la que no existe en la empresa o es de una
    /// marca que el actor no ve ([`marcas_del_actor`], spec 019), `NoExiste`.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: PublicacionId,
    ) -> Result<PublicacionVista, ErrorConsultas> {
        para_leer(&self.empresas, actor, empresa).await?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        self.lectura
            .ver(empresa, id, &marcas)
            .await?
            .ok_or(ErrorConsultas::NoExiste)
    }

    /// Una página con [`LeerPublicaciones::listar`], solo de las marcas que el actor ve ([`marcas_del_actor`], spec 019) y
    /// filtrada por estado si se pide; el cursor de la siguiente es la última fila de la página. Un estado desconocido es
    /// un parámetro inválido.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroPublicaciones<'_>,
    ) -> Result<Pagina<ResumenPublicacion, CursorPublicaciones>, ErrorConsultas> {
        para_leer(&self.empresas, actor, empresa).await?;
        let estado = filtro
            .estado
            .map(Estado::desde_texto)
            .transpose()
            .map_err(invalido)?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        let filas = self
            .lectura
            .listar(empresa, &marcas, estado, filtro.despues, filtro.limite)
            .await?;
        Ok(Pagina::desde_filas(
            filas,
            filtro.limite,
            |f: &ResumenPublicacion| CursorPublicaciones {
                creado_en: f.creado_en,
                id: f.id,
            },
        ))
    }
}

/// Las consultas de pedidos: cómo va el trabajo que produce una publicación. Mismo permiso que ver publicaciones.
pub struct ServicioConsultasPedidos<P, E, V> {
    pedidos: P,
    empresas: E,
    visibles: V,
}

impl<P, E, V> ServicioConsultasPedidos<P, E, V>
where
    P: LeerPedidos,
    E: EstadoDeEmpresa,
    V: LeerMarcasVisibles,
{
    /// Arma las consultas con la lectura de pedidos, el estado de la empresa y las marcas que ve cada persona.
    pub fn nuevo(pedidos: P, empresas: E, visibles: V) -> Self {
        Self {
            pedidos,
            empresas,
            visibles,
        }
    }
}

impl<P, E, V> ConsultasPedidos for ServicioConsultasPedidos<P, E, V>
where
    P: LeerPedidos,
    E: EstadoDeEmpresa,
    V: LeerMarcasVisibles,
{
    /// El pedido con [`LeerPedidos::pedido`], si el actor puede ver publicaciones; el que no existe en la empresa (o es de
    /// otra) es `PedidoNoExiste`, y también el de una marca que el actor no ve ([`marcas_del_actor`], spec 019): igual que `ver`.
    async fn ver_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        trabajo: Uuid,
    ) -> Result<PedidoVista, ErrorConsultas> {
        para_leer(&self.empresas, actor, empresa).await?;
        let pedido = self
            .pedidos
            .pedido(empresa, trabajo)
            .await?
            .ok_or(ErrorConsultas::PedidoNoExiste)?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        if marcas.permite(pedido.marca) {
            Ok(pedido)
        } else {
            Err(ErrorConsultas::PedidoNoExiste)
        }
    }
}
