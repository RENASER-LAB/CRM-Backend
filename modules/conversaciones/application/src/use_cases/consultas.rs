//! Las consultas de chats: comprueban el permiso `chats:ver` del actor, leen las marcas que ve (spec 028) y leen vistas por los
//! puertos de lectura, que filtran por ellas dentro del SQL. No usan puertos ni tipos de escritura (lo vigila `architecture-tests`).

use super::acceso::{estado_empresa, marcas_del_actor};
use super::error::ErrorChats;
use crate::ports::inbound::{ConsultasChats, FiltroBandeja, FiltroDeCanales, VerChat};
use crate::ports::outbound::{
    ConsultaAsesores, ConsultaEmpresa, EstadoEmpresa, FiltroCanales, FiltroLectura, LeerBandeja, LeerCanales,
    LeerChat, LeerLineas, LeerMarcasVisibles, LeerPlantillas, LeerRespuestasRapidas,
};
use crate::vista::{
    AsesorVista, CanalVista, ChatDetalleVista, ChatResumenVista, LineaVista, PlantillaVista,
    RespuestaRapidaVista,
};
use conversaciones_api::Plataforma;
use conversaciones_domain::{Busqueda, CursorBandeja, CursorMensajes, ErrorDato, Seccion};
use kernel::{
    Acceso, Actor, CanalId, ConversacionId, EmpresaId, Limite, MarcasVisibles, Pagina, Permiso, UsuarioId,
};
use std::collections::HashMap;

/// Las consultas, genéricas sobre el almacén de lectura, la consulta a empresas, la de asesores y la de marcas visibles (DIP).
pub struct ServicioConsultasChats<L, E, S, M> {
    lectura: L,
    empresas: E,
    asesores: S,
    marcas: M,
}

impl<L, E, S, M> ServicioConsultasChats<L, E, S, M>
where
    E: ConsultaEmpresa,
{
    pub fn nuevo(lectura: L, empresas: E, asesores: S, marcas: M) -> Self {
        Self {
            lectura,
            empresas,
            asesores,
            marcas,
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

impl<L, E, S, M> ConsultasChats for ServicioConsultasChats<L, E, S, M>
where
    L: LeerLineas + LeerCanales + LeerBandeja + LeerChat + LeerRespuestasRapidas + LeerPlantillas,
    E: ConsultaEmpresa,
    S: ConsultaAsesores,
    M: LeerMarcasVisibles,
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

    /// Los números con [`LeerLineas::lineas`], si el actor tiene `chats:ver`: solo los de las marcas que ve (y los sin marca).
    async fn lineas(&self, actor: &Actor, empresa: EmpresaId) -> Result<Vec<LineaVista>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        Ok(self.lectura.lineas(empresa, &marcas).await?)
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
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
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
            marcas,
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

    /// Un chat con una página de mensajes con [`LeerChat::chat`]; uno que no es de la empresa, o de una marca que el actor no ve,
    /// no existe (404).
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
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        self.lectura
            .chat(
                empresa,
                &marcas,
                chat,
                Limite::desde(pagina.mensajes_limite),
                antes,
            )
            .await?
            .ok_or(ErrorChats::NoExiste)
    }

    /// Las personas a las que se les puede pasar un chat con [`ConsultaAsesores::asesores`] (la API de usuarios), si el actor
    /// tiene `chats:ver`. Con `chat` se lee su marca ([`LeerChat::marca_del_chat`], que no devuelve la de un chat que el actor no ve:
    /// 404) y se queda solo con quienes la ven, con UNA pregunta por todos los asesores
    /// ([`LeerMarcasVisibles::marcas_visibles_de`], la misma regla de `pasar`); un número sin marca no filtra ni pregunta nada.
    async fn asesores(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: Option<ConversacionId>,
    ) -> Result<Vec<AsesorVista>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        let marca = match chat {
            Some(chat) => {
                let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
                self.lectura
                    .marca_del_chat(empresa, &marcas, chat)
                    .await?
                    .ok_or(ErrorChats::NoExiste)?
                    .marca
            }
            None => None,
        };
        let asesores = self.asesores.asesores(empresa).await?;
        let Some(marca) = marca else {
            return Ok(asesores
                .into_iter()
                .map(|(id, nombre)| AsesorVista { id, nombre })
                .collect());
        };
        let ids: Vec<UsuarioId> = asesores.iter().map(|(id, _)| *id).collect();
        let visibles: HashMap<UsuarioId, MarcasVisibles> = self
            .marcas
            .marcas_visibles_de(empresa, &ids)
            .await?
            .into_iter()
            .collect();
        Ok(asesores
            .into_iter()
            .filter(|(id, _)| visibles.get(id).is_some_and(|v| v.permite(marca)))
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

    /// Las plantillas con [`LeerPlantillas::plantillas`], de un número o de todos: solo las de números de las marcas que ve.
    async fn plantillas(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        linea: Option<CanalId>,
    ) -> Result<Vec<PlantillaVista>, ErrorChats> {
        self.para_leer(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        Ok(self.lectura.plantillas(empresa, &marcas, linea).await?)
    }
}
