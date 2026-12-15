//! Las consultas de publicaciones: comprueban el permiso del actor ([`kernel::Actor::pedir_publicaciones`], el mismo que
//! para pedir) y leen vistas por el puerto de lectura, sin pasar por el dominio de escritura (CQRS ligero, §8 de
//! `arquitectura.md`). No usan puertos ni tipos de escritura (lo vigila `architecture-tests`). Implementan
//! [`ConsultasPublicaciones`], que usa el adaptador HTTP.

use crate::ports::inbound::{ConsultasPublicaciones, ErrorConsultas, FiltroPublicaciones};
use crate::ports::outbound::{
    CursorPublicaciones, EstadoDeEmpresa, LeerPublicaciones, PublicacionId, PublicacionVista,
    ResumenPublicacion,
};
use kernel::{Acceso, Actor, EmpresaId, Pagina};
use publicaciones_domain::{ErrorPublicacion, Estado};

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

    /// Para leer: la empresa existe y el actor puede pedir publicaciones en ella. Quien no es de la empresa la ve como
    /// inexistente; quien lo es pero tiene otro rol, sin permiso. Anota las negaciones con [`Acceso::registrar`].
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorConsultas> {
        let activa = self
            .empresas
            .esta_activa(empresa)
            .await?
            .ok_or(ErrorConsultas::Oculto)?;
        match actor
            .pedir_publicaciones(empresa, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => Ok(()),
            Acceso::SinPermiso => Err(ErrorConsultas::SinPermiso),
            Acceso::Oculto => Err(ErrorConsultas::Oculto),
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
        self.para_leer(actor, empresa).await?;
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
        self.para_leer(actor, empresa).await?;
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
