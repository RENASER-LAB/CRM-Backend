//! Las consultas de publicaciones: comprueban el permiso `publicaciones:ver` del actor ([`Permiso::PublicacionesVer`], con
//! [`kernel::Actor::puede`]) y leen vistas por el puerto de lectura, sin pasar por el dominio de escritura (CQRS ligero, §8 de
//! `arquitectura.md`). No usan puertos ni tipos de escritura (lo vigila `architecture-tests`). Implementan
//! [`ConsultasPublicaciones`] y [`ConsultasPedidos`] (cómo va el trabajo que produce una publicación), que usa el adaptador HTTP.

use crate::ports::inbound::{ConsultasPedidos, ConsultasPublicaciones, ErrorConsultas, FiltroPublicaciones};
use crate::ports::outbound::{
    CursorPublicaciones, EstadoDeEmpresa, LeerPedidos, LeerPublicaciones, PedidoVista, PublicacionId,
    PublicacionVista, ResumenPublicacion,
};
use kernel::{Acceso, Actor, EmpresaId, Pagina, Permiso};
use publicaciones_domain::{ErrorPublicacion, Estado};
use uuid::Uuid;

/// Para leer: la empresa existe y el actor tiene `publicaciones:ver` en ella. Quien no es de la empresa la ve como
/// inexistente; quien lo es pero su rol no tiene el permiso, sin permiso. Anota las negaciones con [`Acceso::registrar`]. Lo usan las
/// consultas de publicaciones y las de pedidos: ver cómo va un pedido es lo mismo que ver publicaciones.
async fn para_leer<E: EstadoDeEmpresa>(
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

/// Las consultas, genéricas sobre el almacén de lectura y sobre quien sabe si la empresa está activa (DIP): en producción
/// PostgreSQL y el módulo de empresas; en pruebas, dobles en memoria.
pub struct ServicioConsultasPublicaciones<L, E> {
    lectura: L,
    empresas: E,
}

impl<L, E> ServicioConsultasPublicaciones<L, E>
where
    L: LeerPublicaciones,
    E: EstadoDeEmpresa,
{
    /// Arma las consultas con su lectura y el estado de la empresa.
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self { lectura, empresas }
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

impl<L, E> ConsultasPublicaciones for ServicioConsultasPublicaciones<L, E>
where
    L: LeerPublicaciones,
    E: EstadoDeEmpresa,
{
    /// La publicación con [`LeerPublicaciones::ver`], si el actor puede verlas; la que no existe en la empresa, `NoExiste`.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: PublicacionId,
    ) -> Result<PublicacionVista, ErrorConsultas> {
        para_leer(&self.empresas, actor, empresa).await?;
        self.lectura
            .ver(empresa, id)
            .await?
            .ok_or(ErrorConsultas::NoExiste)
    }

    /// Una página con [`LeerPublicaciones::listar`], filtrada por estado si se pide; el cursor de la siguiente es la última
    /// fila de la página. Un estado desconocido es un parámetro inválido.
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
        let filas = self
            .lectura
            .listar(empresa, estado, filtro.despues, filtro.limite)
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
pub struct ServicioConsultasPedidos<P, E> {
    pedidos: P,
    empresas: E,
}

impl<P, E> ServicioConsultasPedidos<P, E>
where
    P: LeerPedidos,
    E: EstadoDeEmpresa,
{
    /// Arma las consultas con la lectura de pedidos y el estado de la empresa.
    pub fn nuevo(pedidos: P, empresas: E) -> Self {
        Self { pedidos, empresas }
    }
}

impl<P, E> ConsultasPedidos for ServicioConsultasPedidos<P, E>
where
    P: LeerPedidos,
    E: EstadoDeEmpresa,
{
    /// El pedido con [`LeerPedidos::pedido`], si el actor puede ver publicaciones; el que no existe en la empresa (o es de
    /// otra) es `PedidoNoExiste`.
    async fn ver_pedido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        trabajo: Uuid,
    ) -> Result<PedidoVista, ErrorConsultas> {
        para_leer(&self.empresas, actor, empresa).await?;
        self.pedidos
            .pedido(empresa, trabajo)
            .await?
            .ok_or(ErrorConsultas::PedidoNoExiste)
    }
}
