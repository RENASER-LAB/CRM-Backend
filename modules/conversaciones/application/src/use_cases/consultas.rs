//! Las consultas de chats: comprueban el permiso `chats:ver` del actor y leen vistas por los puertos de lectura. No usan
//! puertos ni tipos de escritura (lo vigila `architecture-tests`).

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::ports::inbound::{ConsultasChats, FiltroBandeja, FiltroDeCanales, VerChat};
use crate::ports::outbound::{
    ConsultaAsesores, ConsultaEmpresa, EstadoEmpresa, FiltroCanales, FiltroLectura, LeerBandeja, LeerCanales,
    LeerChat, LeerLineas, LeerPlantillas, LeerRespuestasRapidas,
};
use crate::vista::{
    AsesorVista, CanalVista, ChatDetalleVista, ChatResumenVista, LineaVista, PlantillaVista,
    RespuestaRapidaVista,
};
use conversaciones_api::Plataforma;
use conversaciones_domain::{Busqueda, CursorBandeja, CursorMensajes, ErrorDato, Seccion};
use kernel::{Acceso, Actor, CanalId, ConversacionId, EmpresaId, Limite, Pagina, Permiso};

/// Las consultas, genéricas sobre el almacén de lectura y la consulta a empresas (DIP).
pub struct ServicioConsultasChats<L, E, S> {
    lectura: L,
    empresas: E,
    asesores: S,
}

impl<L, E, S> ServicioConsultasChats<L, E, S>
where
    E: ConsultaEmpresa,
{
    pub fn nuevo(lectura: L, empresas: E, asesores: S) -> Self {
        Self {
            lectura,
            empresas,
            asesores,
        }
    }

    /// Para leer: la empresa existe y el actor tiene `chats:ver` ([`Actor::puede`]). A quien no la ve, como si no existiera; a
    /// un miembro sin el permiso, «sin permiso». Cada negación queda en las trazas con [`Acceso::registrar`]. Es una sola
    /// lectura (el estado de la empresa, por su API) y ninguna escritura.
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorChats> {
        self.con_permiso(actor, empresa, Permiso::ChatsVer).await
    }

    /// Lo mismo para lo que ve quien administra: pide `chats:administrar`.
    async fn para_administrar(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorChats> {
        self.con_permiso(actor, empresa, Permiso::ChatsAdministrar).await
    }

    /// La empresa existe y el actor tiene `permiso` en ella; las negaciones se registran como en [`Self::para_leer`].
    async fn con_permiso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> Result<(), ErrorChats> {
        let activa = estado_empresa(&self.empresas, empresa).await? == EstadoEmpresa::Activa;
        match actor
            .puede(empresa, permiso, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => Ok(()),
            Acceso::SinPermiso => Err(ErrorChats::SinPermiso),
            Acceso::Oculto => Err(ErrorChats::EmpresaNoExiste),
        }
    }
}

impl<L, E, S> ConsultasChats for ServicioConsultasChats<L, E, S>
where
    L: LeerLineas + LeerCanales + LeerBandeja + LeerChat + LeerRespuestasRapidas + LeerPlantillas,
    E: ConsultaEmpresa,
    S: ConsultaAsesores,
{
    /// Los canales con [`LeerCanales::canales`], si el actor tiene `chats:administrar`. La plataforma del filtro, si viene,
    /// tiene que ser una conocida (422 con campo `plataforma`).
    async fn canales(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroDeCanales,
    ) -> Result<Vec<CanalVista>, ErrorChats> {
        self.para_administrar(actor, empresa).await?;
        let plataforma = f
            .plataforma
            .as_deref()
            .map(|p| {
                Plataforma::desde_codigo(p).ok_or_else(|| {
                    ErrorDato::nuevo("plataforma", "usa uno de: facebook, instagram, tiktok, whatsapp")
                })
            })
            .transpose()?;
        let filtro = FiltroCanales {
            plataforma,
            marca: f.marca_id,
        };
        Ok(self.lectura.canales(empresa, filtro).await?)
    }

    /// Los números con [`LeerLineas::lineas`], si el actor tiene `chats:ver`.
    async fn lineas(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<LineaVista>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        Ok(self.lectura.lineas(empresa).await?)
    }

    /// Interpreta el filtro (sección, búsqueda y cursor) y lee una página con [`LeerBandeja::bandeja`]; el cursor de la
    /// siguiente sale del último chat devuelto.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroBandeja,
    ) -> Result<Pagina<ChatResumenVista, CursorBandeja>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        let limite = Limite::desde(f.limite);
        let filtro = FiltroLectura {
            linea: f.linea,
            estado: f
                .seccion
                .as_deref()
                .map(Seccion::desde_texto)
                .transpose()?
                .map(Seccion::estado),
            busqueda: f.q.as_deref().map(Busqueda::interpretar).transpose()?.flatten(),
            despues: f
                .despues
                .as_deref()
                .map(str::parse::<CursorBandeja>)
                .transpose()?,
            limite,
        };
        let filas = self.lectura.bandeja(empresa, &filtro).await?;
        Ok(Pagina::desde_filas(filas, limite, |c: &ChatResumenVista| {
            CursorBandeja {
                rango: c.estado.rango(),
                ultimo_mensaje_en: c.ultimo_mensaje_en,
                id: c.id,
            }
        }))
    }

    /// Un chat con una página de mensajes con [`LeerChat::chat`]; uno que no es de la empresa no existe (404).
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        pagina: VerChat,
    ) -> Result<ChatDetalleVista, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        let antes = pagina
            .antes
            .as_deref()
            .map(str::parse::<CursorMensajes>)
            .transpose()?;
        self.lectura
            .chat(empresa, chat, Limite::desde(pagina.mensajes_limite), antes)
            .await?
            .ok_or(ErrorChats::NoExiste)
    }

    /// Las personas a las que se les puede pasar un chat con [`ConsultaAsesores::asesores`] (la API de usuarios), si el actor
    /// tiene `chats:ver`.
    async fn asesores(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<AsesorVista>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        let personas = self.asesores.asesores(empresa).await?;
        Ok(personas
            .into_iter()
            .map(|(id, nombre)| AsesorVista { id, nombre })
            .collect())
    }

    /// Las respuestas rápidas con [`LeerRespuestasRapidas::respuestas_rapidas`].
    async fn respuestas_rapidas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
    ) -> Result<Vec<RespuestaRapidaVista>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        Ok(self.lectura.respuestas_rapidas(empresa).await?)
    }

    /// Las plantillas con [`LeerPlantillas::plantillas`], de un número o de todos.
    async fn plantillas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        linea: Option<CanalId>,
    ) -> Result<Vec<PlantillaVista>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        Ok(self.lectura.plantillas(empresa, linea).await?)
    }
}
