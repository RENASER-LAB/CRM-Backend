//! Las consultas de chats: comprueban el permiso `chats:ver` del actor, leen las marcas que ve (spec 027) y leen vistas por los
//! puertos de lectura, que filtran por ellas dentro del SQL. No usan puertos ni tipos de escritura (lo vigila `architecture-tests`).

use super::acceso::{estado_empresa, marcas_del_actor};
use super::error::ErrorChats;
use crate::ports::inbound::{ConsultasChats, FiltroBandeja, VerChat};
use crate::ports::outbound::{
    ConsultaAsesores, ConsultaEmpresa, EstadoEmpresa, FiltroLectura, LeerBandeja, LeerChat, LeerLineas,
    LeerMarcasVisibles, LeerPlantillas, LeerRespuestasRapidas,
};
use crate::vista::{
    AsesorVista, ChatDetalleVista, ChatResumenVista, LineaVista, PlantillaVista, RespuestaRapidaVista,
};
use conversaciones_domain::{Busqueda, CursorBandeja, CursorMensajes, Seccion};
use kernel::{Acceso, Actor, CanalId, ConversacionId, EmpresaId, Limite, Pagina, Permiso};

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

impl<L, E, S, M> ConsultasChats for ServicioConsultasChats<L, E, S, M>
where
    L: LeerLineas + LeerBandeja + LeerChat + LeerRespuestasRapidas + LeerPlantillas,
    E: ConsultaEmpresa,
    S: ConsultaAsesores,
    M: LeerMarcasVisibles,
{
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
