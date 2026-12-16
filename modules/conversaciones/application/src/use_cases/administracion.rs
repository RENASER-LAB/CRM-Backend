//! La administración de chats: comprueba `chats:administrar`, valida con el dominio y guarda por los puertos de escritura. Toda
//! escritura exige que la empresa exista y esté activa. El responsable de un número tiene que ser una persona del equipo que
//! atiende chats ([`ConsultaAsesores`]).

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::ports::inbound::{
    AdministrarChats, CambiarLinea, CambiarPlantilla, CambiarRespuesta, DatosLinea, DatosPlantilla,
    DatosRespuesta,
};
use crate::ports::outbound::{
    ConsultaAsesores, ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarLinea, GuardarPlantilla,
    GuardarRespuestaRapida,
};
use crate::vista::{LineaVista, PlantillaVista, RespuestaRapidaVista};
use conversaciones_domain::{
    CambiosLinea, CambiosPlantilla, CambiosRespuesta, ErrorDato, NuevaLinea, NuevaPlantilla, NuevaRespuesta,
};
use kernel::{Acceso, Actor, Autor, CanalId, EmpresaId, Permiso, PlantillaId, UsuarioId};
use uuid::Uuid;

/// Los casos de uso de administración, genéricos sobre el almacén, la consulta a empresas y la consulta a asesores (DIP).
pub struct ServicioAdministracionChats<A, E, S> {
    almacen: A,
    empresas: E,
    asesores: S,
}

impl<A, E, S> ServicioAdministracionChats<A, E, S>
where
    E: ConsultaEmpresa,
    S: ConsultaAsesores,
{
    pub fn nuevo(almacen: A, empresas: E, asesores: S) -> Self {
        Self {
            almacen,
            empresas,
            asesores,
        }
    }

    /// Para cambiar algo: el actor tiene `chats:administrar` ([`Actor::puede`]) y la empresa está activa. Otro miembro recibe
    /// «sin permiso»; quien no la ve, «no existe»; una empresa suspendida no admite cambios. Cada negación queda en las trazas
    /// con [`Acceso::registrar`].
    async fn exigir(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorChats> {
        let estado = estado_empresa(&self.empresas, empresa).await?;
        match actor
            .puede(
                empresa,
                Permiso::ChatsAdministrar,
                estado == EstadoEmpresa::Activa,
            )
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => Err(ErrorChats::EmpresaNoExiste),
            Acceso::SinPermiso => Err(ErrorChats::SinPermiso),
            Acceso::Permitido if estado == EstadoEmpresa::Suspendida => Err(ErrorChats::EmpresaSuspendida),
            Acceso::Permitido => Ok(()),
        }
    }

    /// Que el responsable (si hay) sea una persona del equipo que atiende chats; si no, es un dato inválido del campo.
    async fn responsable_valido(
        &self,
        empresa: EmpresaId,
        responsable: Option<UsuarioId>,
    ) -> Result<(), ErrorChats> {
        let Some(persona) = responsable else {
            return Ok(());
        };
        if self.asesores.es_asesor(empresa, persona).await? {
            Ok(())
        } else {
            Err(ErrorDato::nuevo(
                "responsable_id",
                "esa persona no es del equipo o no puede atender chats",
            )
            .into())
        }
    }
}

impl<A, E, S> AdministrarChats for ServicioAdministracionChats<A, E, S>
where
    A: GuardarLinea + GuardarPlantilla + GuardarRespuestaRapida,
    E: ConsultaEmpresa,
    S: ConsultaAsesores,
{
    /// Primero el permiso, después los datos ([`NuevaLinea::nuevo`]) y el responsable, y al final [`GuardarLinea::crear_linea`].
    async fn crear_linea(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosLinea,
    ) -> Result<LineaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let nueva = NuevaLinea::nuevo(
            &d.nombre,
            &d.telefono,
            d.marca_id,
            d.responsable_id,
            d.client_id.as_deref(),
            &d.usos,
        )?;
        self.responsable_valido(empresa, nueva.responsable).await?;
        Ok(self
            .almacen
            .crear_linea(&Autor::equipo(actor), empresa, &nueva)
            .await?)
    }

    /// Lo mismo al editar: [`CambiosLinea::nuevo`], el responsable si cambia y [`GuardarLinea::editar_linea`] con la versión.
    async fn editar_linea(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        linea: CanalId,
        d: CambiarLinea,
    ) -> Result<LineaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let cambios = CambiosLinea::nuevo(
            d.nombre.as_deref(),
            d.marca_id,
            d.responsable_id,
            d.client_id.as_ref().map(|c| c.as_deref()),
            d.usos.as_deref(),
        )?;
        self.responsable_valido(empresa, cambios.responsable.flatten())
            .await?;
        Ok(self
            .almacen
            .editar_linea(&Autor::equipo(actor), empresa, linea, d.version, &cambios)
            .await?)
    }

    /// [`NuevaPlantilla::nuevo`] y [`GuardarPlantilla::crear_plantilla`]; un número que no es de la empresa es un dato inválido
    /// de `linea_id`.
    async fn crear_plantilla(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosPlantilla,
    ) -> Result<PlantillaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let nueva = NuevaPlantilla::nuevo(
            d.linea_id,
            &d.nombre,
            &d.idioma,
            &d.categoria,
            &d.cuerpo,
            d.estado_meta.as_deref(),
        )?;
        self.almacen
            .crear_plantilla(&Autor::equipo(actor), empresa, &nueva)
            .await
            .map_err(|e| match e {
                ErrorGuardar::LineaNoExiste => {
                    ErrorDato::nuevo("linea_id", "ese número no existe en la empresa").into()
                }
                otro => ErrorChats::from(otro),
            })
    }

    /// [`CambiosPlantilla::nuevo`] y [`GuardarPlantilla::editar_plantilla`] con la versión.
    async fn editar_plantilla(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        plantilla: PlantillaId,
        d: CambiarPlantilla,
    ) -> Result<PlantillaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let cambios = CambiosPlantilla::nuevo(
            d.nombre.as_deref(),
            d.idioma.as_deref(),
            d.categoria.as_deref(),
            d.cuerpo.as_deref(),
            d.estado_meta.as_deref(),
        )?;
        Ok(self
            .almacen
            .editar_plantilla(&Autor::equipo(actor), empresa, plantilla, d.version, &cambios)
            .await?)
    }

    /// [`NuevaRespuesta::nuevo`] y [`GuardarRespuestaRapida::crear_respuesta_rapida`].
    async fn crear_respuesta_rapida(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosRespuesta,
    ) -> Result<RespuestaRapidaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let nueva = NuevaRespuesta::nuevo(&d.titulo, &d.texto)?;
        Ok(self
            .almacen
            .crear_respuesta_rapida(&Autor::equipo(actor), empresa, &nueva)
            .await?)
    }

    /// [`CambiosRespuesta::nuevo`] y [`GuardarRespuestaRapida::editar_respuesta_rapida`] con la versión.
    async fn editar_respuesta_rapida(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        respuesta: Uuid,
        d: CambiarRespuesta,
    ) -> Result<RespuestaRapidaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let cambios = CambiosRespuesta::nuevo(d.titulo.as_deref(), d.texto.as_deref())?;
        Ok(self
            .almacen
            .editar_respuesta_rapida(&Autor::equipo(actor), empresa, respuesta, d.version, &cambios)
            .await?)
    }
}
