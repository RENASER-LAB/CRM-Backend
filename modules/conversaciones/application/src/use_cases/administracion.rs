//! La administración de chats: comprueba `chats:administrar`, valida con el dominio y guarda por los puertos de escritura. Toda
//! escritura exige que la empresa exista y esté activa. El responsable de un número tiene que ser una persona del equipo que
//! atiende chats ([`ConsultaAsesores`]).

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::ports::inbound::{
    AdministrarChats, CambiarCanal, CambiarLinea, CambiarPlantilla, CambiarRespuesta, DatosCanal, DatosLinea,
    DatosPlantilla, DatosRespuesta,
};
use crate::ports::outbound::{
    ConsultaAsesores, ConsultaEmpresa, ErrorGuardar, EstadoEmpresa, GuardarCanal, GuardarLinea,
    GuardarPlantilla, GuardarRespuestaRapida,
};
use crate::vista::{CanalVista, LineaVista, PlantillaVista, RespuestaRapidaVista};
use conversaciones_domain::{
    CambiosCanal, CambiosLinea, CambiosPlantilla, CambiosRespuesta, ErrorDato, NuevaLinea, NuevaPlantilla,
    NuevaRespuesta, NuevoCanal,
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

    /// Lo que solo decide la plataforma: enlazar la cuenta de servicio del bot de un número (`client_id`) y aprobar o rechazar una
    /// plantilla (`estado_meta`). Solo admin-plataforma ([`Actor::administrar_plataforma`]); el Administrador de la empresa
    /// recibe «sin permiso» aunque tenga `chats:administrar`, así no puede apropiarse de la cuenta de otra empresa ni dar por
    /// aprobado lo que Meta no aprobó. Se llama solo cuando el pedido trae el campo; la negación queda en las trazas.
    fn exigir_plataforma(actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorChats> {
        match actor.administrar_plataforma().registrar(actor, Some(empresa)) {
            Acceso::Permitido => Ok(()),
            _ => Err(ErrorChats::SinPermiso),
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
    A: GuardarLinea + GuardarCanal + GuardarPlantilla + GuardarRespuestaRapida,
    E: ConsultaEmpresa,
    S: ConsultaAsesores,
{
    /// Permiso y empresa activa ([`Self::exigir`]), los datos ([`NuevoCanal::nuevo`]) y [`GuardarCanal::crear_canal`]. Una marca
    /// que no es de la empresa la rechaza el almacén (422 con campo `marca_id`); la plataforma, el dominio.
    async fn crear_canal(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosCanal,
    ) -> Result<CanalVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let nuevo = NuevoCanal::nuevo(
            &d.plataforma,
            &d.nombre,
            &d.id_externo,
            d.marca_id,
            d.requiere_autorizacion,
        )?;
        self.almacen
            .crear_canal(&Autor::equipo(actor), empresa, &nuevo)
            .await
            .map_err(|e| ErrorChats::para(actor, e))
    }

    /// Lo mismo al editar: [`CambiosCanal::nuevo`] y [`GuardarCanal::editar_canal`] con la versión. Uno de WhatsApp no se edita
    /// aquí (422 con campo `canal`).
    async fn editar_canal(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        canal: CanalId,
        d: CambiarCanal,
    ) -> Result<CanalVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        let cambios = CambiosCanal::nuevo(
            d.nombre.as_deref(),
            d.marca_id,
            d.estado.as_deref(),
            d.requiere_autorizacion,
        )?;
        Ok(self
            .almacen
            .editar_canal(&Autor::equipo(actor), empresa, canal, d.version, &cambios)
            .await?)
    }

    /// Primero el permiso (y, si trae `client_id`, que sea admin-plataforma), después los datos ([`NuevaLinea::nuevo`]) y el
    /// responsable, y al final [`GuardarLinea::crear_linea`].
    async fn crear_linea(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosLinea,
    ) -> Result<LineaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        if d.client_id.is_some() {
            Self::exigir_plataforma(actor, empresa)?;
        }
        let nueva = NuevaLinea::nuevo(
            &d.nombre,
            &d.telefono,
            d.marca_id,
            d.responsable_id,
            d.client_id.as_deref(),
            &d.usos,
        )?;
        self.responsable_valido(empresa, nueva.responsable).await?;
        self.almacen
            .crear_linea(&Autor::equipo(actor), empresa, &nueva)
            .await
            .map_err(|e| ErrorChats::para(actor, e))
    }

    /// Lo mismo al editar: [`CambiosLinea::nuevo`], el responsable si cambia y [`GuardarLinea::editar_linea`] con la versión. El
    /// `client_id` (también para quitarlo) es solo de admin-plataforma.
    async fn editar_linea(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        linea: CanalId,
        d: CambiarLinea,
    ) -> Result<LineaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        if d.client_id.is_some() {
            Self::exigir_plataforma(actor, empresa)?;
        }
        let cambios = CambiosLinea::nuevo(
            d.nombre.as_deref(),
            d.marca_id,
            d.responsable_id,
            d.client_id.as_ref().map(|c| c.as_deref()),
            d.usos.as_deref(),
        )?;
        self.responsable_valido(empresa, cambios.responsable.flatten())
            .await?;
        self.almacen
            .editar_linea(&Autor::equipo(actor), empresa, linea, d.version, &cambios)
            .await
            .map_err(|e| ErrorChats::para(actor, e))
    }

    /// [`NuevaPlantilla::nuevo`] y [`GuardarPlantilla::crear_plantilla`]; nace `pendiente` y solo admin-plataforma puede fijar otro
    /// `estado_meta`. Un número que no es de la empresa es un dato inválido de `linea_id`.
    async fn crear_plantilla(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosPlantilla,
    ) -> Result<PlantillaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        if d.estado_meta.is_some() {
            Self::exigir_plataforma(actor, empresa)?;
        }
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

    /// [`CambiosPlantilla::nuevo`] y [`GuardarPlantilla::editar_plantilla`] con la versión. Solo admin-plataforma manda
    /// `estado_meta`; si cambia el nombre, el idioma, la categoría o el cuerpo, el almacén la devuelve a `pendiente`.
    async fn editar_plantilla(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        plantilla: PlantillaId,
        d: CambiarPlantilla,
    ) -> Result<PlantillaVista, ErrorChats> {
        self.exigir(actor, empresa).await?;
        if d.estado_meta.is_some() {
            Self::exigir_plataforma(actor, empresa)?;
        }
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
