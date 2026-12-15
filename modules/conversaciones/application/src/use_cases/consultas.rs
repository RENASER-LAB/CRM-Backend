//! Las consultas de chats: comprueban el permiso `chats:ver` del actor y leen vistas por los puertos de lectura. No usan
//! puertos ni tipos de escritura (lo vigila `architecture-tests`).

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::ports::inbound::{ConsultasChats, FiltroBandeja, VerChat};
use crate::ports::outbound::{
    ConsultaEmpresa, EstadoEmpresa, FiltroLectura, LeerBandeja, LeerChat, LeerLineas, LeerPlantillas,
    LeerRespuestasRapidas,
};
use crate::vista::{ChatDetalleVista, ChatResumenVista, LineaVista, PlantillaVista, RespuestaRapidaVista};
use conversaciones_domain::{Busqueda, CursorBandeja, CursorMensajes, Seccion};
use kernel::{Acceso, Actor, CanalId, ConversacionId, EmpresaId, Limite, Pagina, Permiso};

/// Las consultas, genéricas sobre el almacén de lectura y la consulta a empresas (DIP).
pub struct ServicioConsultasChats<L, E> {
    lectura: L,
    empresas: E,
}

impl<L, E> ServicioConsultasChats<L, E>
where
    E: ConsultaEmpresa,
{
    pub fn nuevo(lectura: L, empresas: E) -> Self {
        Self { lectura, empresas }
    }

    /// Para leer: la empresa existe y el actor tiene `chats:ver` ([`Actor::puede`]). A quien no la ve, como si no existiera; a
    /// un miembro sin el permiso, «sin permiso». Cada negación queda en las trazas con [`Acceso::registrar`]. Es una sola
    /// lectura (el estado de la empresa, por su API) y ninguna escritura.
    async fn para_leer(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorChats> {
        let activa = estado_empresa(&self.empresas, empresa).await? == EstadoEmpresa::Activa;
        match actor
            .puede(empresa, Permiso::ChatsVer, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => Ok(()),
            Acceso::SinPermiso => Err(ErrorChats::SinPermiso),
            Acceso::Oculto => Err(ErrorChats::EmpresaNoExiste),
        }
    }
}

impl<L, E> ConsultasChats for ServicioConsultasChats<L, E>
where
    L: LeerLineas + LeerBandeja + LeerChat + LeerRespuestasRapidas + LeerPlantillas,
    E: ConsultaEmpresa,
{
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
