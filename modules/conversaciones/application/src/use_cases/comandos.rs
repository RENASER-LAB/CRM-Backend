//! Los comandos del equipo: comprueban el permiso `chats:atender`, cargan el chat, aplican la transición del dominio y la
//! guardan por los puertos de escritura con la versión leída. Toda escritura exige que la empresa exista y esté activa.
//! Quien actúa solo toca chats de las marcas que ve (spec 028): el de una marca que no ve no existe (404). La persona que actúa sale de su membresía activa en la empresa: un admin-plataforma sin membresía no puede tomar un chat
//! porque no habría un asesor al que apuntar.

use super::acceso::{estado_empresa, marcas_del_actor};
use super::error::ErrorChats;
use crate::ports::inbound::{Anotar, ComandosChats, PasarChat, ResolverChat, ResponderChat};
use crate::ports::outbound::{
    CargarChat, CargarMensaje, CargarPlantilla, ChatCargado, ConsultaAsesores, ConsultaEmpresa,
    EstadoEmpresa, GuardarCambio, GuardarLectura, GuardarNota, GuardarReenvio, GuardarRespuesta,
    LeerMarcasVisibles, Reloj,
};
use crate::vista::{ChatEstadoVista, MensajeVista, NotaVista};
use conversaciones_domain::{
    AutorMensaje, Cambio, Conversacion, ErrorChat, ErrorDato, MotivoCierre, Nota, NotaDePase, Saliente,
    TextoMensaje,
};
use kernel::{Acceso, Actor, Autor, ConversacionId, EmpresaId, MarcaId, MensajeId, Permiso, UsuarioId};

/// Los comandos del equipo, genéricos sobre el almacén, la consulta a empresas, la consulta a asesores, el reloj y la consulta de
/// marcas visibles (DIP).
pub struct ServicioComandosChats<A, E, S, R, M> {
    almacen: A,
    empresas: E,
    asesores: S,
    reloj: R,
    marcas: M,
}

impl<A, E, S, R, M> ServicioComandosChats<A, E, S, R, M>
where
    A: CargarChat + GuardarCambio,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
{
    pub fn nuevo(almacen: A, empresas: E, asesores: S, reloj: R, marcas: M) -> Self {
        Self {
            almacen,
            empresas,
            asesores,
            reloj,
            marcas,
        }
    }

    /// Para cambiar algo: el actor tiene `chats:atender` ([`Actor::puede`]) y la empresa está activa; devuelve la persona
    /// que actúa. Otro miembro recibe «sin permiso»; quien no la ve, «no existe»; una empresa suspendida no admite cambios.
    /// Cada negación queda en las trazas con [`Acceso::registrar`]. Un actor sin membresía activa en la empresa (el
    /// admin-plataforma) pasa el permiso pero no es una persona del equipo: «sin permiso».
    async fn exigir(&self, actor: &Actor, empresa: EmpresaId) -> Result<UsuarioId, ErrorChats> {
        let estado = estado_empresa(&self.empresas, empresa).await?;
        match actor
            .puede(empresa, Permiso::ChatsAtender, estado == EstadoEmpresa::Activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => return Err(ErrorChats::EmpresaNoExiste),
            Acceso::SinPermiso => return Err(ErrorChats::SinPermiso),
            Acceso::Permitido if estado == EstadoEmpresa::Suspendida => {
                return Err(ErrorChats::EmpresaSuspendida);
            }
            Acceso::Permitido => {}
        }
        let es_del_equipo = actor.membresias.iter().any(|m| m.empresa == empresa && m.activa);
        match actor.usuario.filter(|_| es_del_equipo) {
            Some(persona) => Ok(persona),
            None => {
                Acceso::SinPermiso.registrar(actor, Some(empresa));
                Err(ErrorChats::SinPermiso)
            }
        }
    }

    /// Carga el chat con [`CargarChat::cargar`]; si no es de la empresa, no existe (404). Si el número del chat tiene marca, lee
    /// las marcas que ve el actor ([`marcas_del_actor`]) y, si no la ve, tampoco existe (404): lo de otra marca no se revela y
    /// nada cambia. Un número sin marca no pregunta nada más.
    async fn cargar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> Result<ChatCargado, ErrorChats> {
        let cargado = self
            .almacen
            .cargar(empresa, chat)
            .await?
            .ok_or(ErrorChats::NoExiste)?;
        if let Some(marca) = cargado.marca
            && !marcas_del_actor(&self.marcas, actor, empresa)
                .await?
                .permite(marca)
        {
            return Err(ErrorChats::NoExiste);
        }
        Ok(cargado)
    }

    /// Que `persona` vea `marca` según [`LeerMarcasVisibles::marcas_visibles`] (la misma regla que al abrir un chat); si no, un
    /// dato inválido del campo `a` (422), porque se le dejaría un chat que recibe como 404. La usa [`ComandosChats::pasar`].
    async fn exigir_que_vea_la_marca(
        &self,
        empresa: EmpresaId,
        persona: UsuarioId,
        marca: MarcaId,
    ) -> Result<(), ErrorChats> {
        if self
            .marcas
            .marcas_visibles(empresa, persona)
            .await?
            .permite(marca)
        {
            return Ok(());
        }
        Err(ErrorDato::nuevo("a", "esa persona no ve la marca de este chat").into())
    }

    /// Guarda la transición con [`GuardarCambio::guardar_cambio`] y devuelve cómo quedó el chat con su versión nueva.
    async fn guardar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        conversacion: &Conversacion,
        cambio: &Cambio,
    ) -> Result<ChatEstadoVista, ErrorChats> {
        let version = self
            .almacen
            .guardar_cambio(&Autor::equipo(actor), empresa, conversacion, cambio)
            .await?;
        Ok(ChatEstadoVista {
            id: conversacion.id(),
            estado: conversacion.estado(),
            asesor: conversacion.asesor(),
            motivo_cierre: conversacion.motivo_cierre(),
            version,
        })
    }
}

impl<A, E, S, R, M> ComandosChats for ServicioComandosChats<A, E, S, R, M>
where
    A: CargarChat
        + CargarMensaje
        + CargarPlantilla
        + GuardarCambio
        + GuardarRespuesta
        + GuardarNota
        + GuardarLectura
        + GuardarReenvio,
    E: ConsultaEmpresa,
    S: ConsultaAsesores,
    R: Reloj,
    M: LeerMarcasVisibles,
{
    /// Primero el permiso ([`Self::exigir`]), después [`Conversacion::tomar`] con el responsable del número y al final
    /// [`Self::guardar`]: si otra persona lo tomó entre la lectura y el guardado, la versión no coincide (409).
    async fn tomar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> Result<ChatEstadoVista, ErrorChats> {
        let persona = self.exigir(actor, empresa).await?;
        let mut cargado = self.cargar(actor, empresa, chat).await?;
        let cambio = cargado.conversacion.tomar(persona, cargado.responsable)?;
        self.guardar(actor, empresa, &cargado.conversacion, &cambio).await
    }

    /// Arma lo que se dice (texto o plantilla, uno solo), lo valida con [`Conversacion::responder`] (dueño del chat y
    /// ventana de 24 h con la hora del [`Reloj`]) y lo guarda con su salida en [`GuardarRespuesta`].
    async fn responder(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: ResponderChat,
    ) -> Result<MensajeVista, ErrorChats> {
        let persona = self.exigir(actor, empresa).await?;
        let cargado = self.cargar(actor, empresa, chat).await?;
        let saliente = match (datos.contenido, datos.plantilla_id) {
            (Some(texto), None) => Saliente::Texto(TextoMensaje::nuevo(&texto)?),
            (None, Some(id)) => match self.almacen.plantilla(empresa, id).await? {
                Some(p) => Saliente::Plantilla(p),
                None => return Err(ErrorChat::PlantillaNoDisponible.into()),
            },
            _ => {
                return Err(ErrorDato::nuevo(
                    "contenido",
                    "envía el contenido o la plantilla_id, uno solo de los dos",
                )
                .into());
            }
        };
        let mensaje = cargado
            .conversacion
            .responder(persona, saliente, self.reloj.ahora())?;
        let guardado = self
            .almacen
            .guardar_respuesta(&Autor::equipo(actor), empresa, &cargado.conversacion, &mensaje)
            .await?;
        Ok(MensajeVista {
            id: guardado.id,
            autor: AutorMensaje::Equipo,
            autor_id: Some(persona),
            desde: Some("crm".to_owned()),
            tipo: mensaje.tipo,
            contenido: Some(mensaje.contenido),
            plantilla_id: mensaje.plantilla,
            estado_entrega: None,
            enviado_en: guardado.enviado_en,
        })
    }

    /// La nota se valida primero; después [`Conversacion::pasar`] (dueño del chat, no a sí mismo) y, antes de guardar,
    /// que la persona de destino sea del equipo con `chats:atender` ([`ConsultaAsesores::es_asesor`]) y, si el número del chat
    /// tiene marca, que la vea ([`Self::exigir_que_vea_la_marca`]): si no, 422 en `a` y nada cambia (spec 028, 028-R7).
    async fn pasar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: PasarChat,
    ) -> Result<ChatEstadoVista, ErrorChats> {
        let persona = self.exigir(actor, empresa).await?;
        let nota = NotaDePase::nuevo(&datos.nota)?;
        let mut cargado = self.cargar(actor, empresa, chat).await?;
        let cambio = cargado.conversacion.pasar(persona, datos.a, nota)?;
        if !self.asesores.es_asesor(empresa, datos.a).await? {
            return Err(
                ErrorDato::nuevo("a", "esa persona no es del equipo o no puede atender chats").into(),
            );
        }
        if let Some(marca) = cargado.marca {
            self.exigir_que_vea_la_marca(empresa, datos.a, marca).await?;
        }
        self.guardar(actor, empresa, &cargado.conversacion, &cambio).await
    }

    /// El motivo se valida con [`MotivoCierre::desde_texto`]; después [`Conversacion::resolver`] y [`Self::guardar`].
    async fn resolver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: ResolverChat,
    ) -> Result<ChatEstadoVista, ErrorChats> {
        let persona = self.exigir(actor, empresa).await?;
        let motivo = MotivoCierre::desde_texto(&datos.motivo)?;
        let mut cargado = self.cargar(actor, empresa, chat).await?;
        let cambio = cargado.conversacion.resolver(persona, motivo)?;
        self.guardar(actor, empresa, &cargado.conversacion, &cambio).await
    }

    /// Marca el chat como leído con [`GuardarLectura::marcar_leido`]: lo puede hacer quien tiene `chats:atender`, tenga o no
    /// el chat (como anotar). No carga el chat: le pasa al almacén las marcas que ve el actor y el filtro va dentro del `UPDATE`
    /// (un chat de una marca que no ve es 404).
    async fn marcar_leido(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> Result<(), ErrorChats> {
        self.exigir(actor, empresa).await?;
        let marcas = marcas_del_actor(&self.marcas, actor, empresa).await?;
        Ok(self
            .almacen
            .marcar_leido(&Autor::equipo(actor), empresa, &marcas, chat)
            .await?)
    }

    /// Lee el mensaje del equipo ([`CargarMensaje`]), su chat y, si es una plantilla, la plantilla como está hoy
    /// ([`CargarPlantilla`]); deja que [`Conversacion::reenviar`] decida (dueño del chat, mensaje fallido, ventana para el texto con
    /// la hora del [`Reloj`] y plantilla todavía aprobada) y lo vuelve a poner en la cola con [`GuardarReenvio`], que comprueba
    /// otra vez en la misma sentencia que el chat siga siendo de `persona`. Devuelve el mensaje, ya sin estado de entrega.
    async fn reenviar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        mensaje: MensajeId,
    ) -> Result<MensajeVista, ErrorChats> {
        let persona = self.exigir(actor, empresa).await?;
        let m = self
            .almacen
            .mensaje(empresa, mensaje)
            .await?
            .ok_or(ErrorChats::NoExiste)?;
        let cargado = self.cargar(actor, empresa, m.conversacion).await?;
        let plantilla = match m.plantilla {
            Some(id) => self.almacen.plantilla(empresa, id).await?,
            None => None,
        };
        cargado
            .conversacion
            .reenviar(persona, m.tipo, m.entrega, plantilla.as_ref(), self.reloj.ahora())?;
        self.almacen
            .guardar_reenvio(&Autor::equipo(actor), empresa, persona, mensaje)
            .await?;
        Ok(MensajeVista {
            id: m.id,
            autor: AutorMensaje::Equipo,
            autor_id: m.autor,
            desde: Some("crm".to_owned()),
            tipo: m.tipo,
            contenido: m.contenido,
            plantilla_id: m.plantilla,
            estado_entrega: None,
            enviado_en: m.enviado_en,
        })
    }

    /// Guarda el apunte sobre la persona del chat con [`GuardarNota`]. Lo puede hacer quien tiene `chats:atender`, tenga o
    /// no el chat (como `puedeAnotar` del frontend).
    async fn anotar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        chat: ConversacionId,
        datos: Anotar,
    ) -> Result<NotaVista, ErrorChats> {
        let persona = self.exigir(actor, empresa).await?;
        let nota = Nota::nuevo(&datos.texto)?;
        let cargado = self.cargar(actor, empresa, chat).await?;
        let guardada = self
            .almacen
            .guardar_nota(
                &Autor::equipo(actor),
                empresa,
                chat,
                cargado.conversacion.contacto(),
                persona,
                &nota,
            )
            .await?;
        Ok(NotaVista {
            id: guardada.id,
            autor: persona,
            texto: nota.como_texto().to_owned(),
            creado_en: guardada.creado_en,
        })
    }
}
