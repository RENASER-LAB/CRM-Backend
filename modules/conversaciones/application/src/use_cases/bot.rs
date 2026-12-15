//! Lo que el bot externo registra y pide: mensajes entrantes y suyos, el pase a humano, la calificación y la cola de salida.
//! No hay actor: el bot ya se autenticó con su cuenta de servicio y todo queda en la auditoría como `sistema`. Toda
//! operación exige que la empresa exista y esté activa. Cuando Meta envíe directo, usará [`SalidaDeMensajes`] sobre este
//! mismo servicio.

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::ports::inbound::{ComandosBot, EntranteDelBot, MensajeDelBot, PedirPaseDelBot};
use crate::ports::outbound::{
    CargarChat, ColaDeSalida, ConsultaEmpresa, ContactosDelChat, EntranteAGuardar, EstadoEmpresa,
    GuardarCalificacion, GuardarCambio, GuardarEntrante, GuardarMensajeDelBot, ReconocerEntrante, Reloj,
};
use crate::vista::{ChatEstadoVista, EntranteRegistrado};
use conversaciones_api::{
    ConfirmacionDeEntrega, Entrega, ErrorSalida, LOTE_MAXIMO, LOTE_POR_DEFECTO, MensajeParaEnviar,
    SalidaDeMensajes,
};
use conversaciones_domain::{
    ErrorDato, EstadoEntrega, IdExterno, MensajeNuevo, MotivoDePase, NuevaCalificacion, ResumenDePase,
    TelefonoDeLinea, Tema,
};
use kernel::{Autor, ConversacionId, EmpresaId, MensajeId};

/// Pasa el estado de la entrega de la API pública al del dominio.
const fn al_dominio(e: Entrega) -> EstadoEntrega {
    match e {
        Entrega::Enviado => EstadoEntrega::Enviado,
        Entrega::Entregado => EstadoEntrega::Entregado,
        Entrega::Leido => EstadoEntrega::Leido,
        Entrega::Fallido => EstadoEntrega::Fallido,
    }
}

/// Pasa el estado de la entrega del dominio al de la API pública.
const fn a_la_api(e: EstadoEntrega) -> Entrega {
    match e {
        EstadoEntrega::Enviado => Entrega::Enviado,
        EstadoEntrega::Entregado => Entrega::Entregado,
        EstadoEntrega::Leido => Entrega::Leido,
        EstadoEntrega::Fallido => Entrega::Fallido,
    }
}

/// Los casos de uso del bot, genéricos sobre el almacén, la consulta a empresas, los contactos y el reloj (DIP).
pub struct ServicioComandosBot<A, E, C, R> {
    almacen: A,
    empresas: E,
    contactos: C,
    reloj: R,
}

impl<A, E, C, R> ServicioComandosBot<A, E, C, R>
where
    E: ConsultaEmpresa,
{
    pub fn nuevo(almacen: A, empresas: E, contactos: C, reloj: R) -> Self {
        Self {
            almacen,
            empresas,
            contactos,
            reloj,
        }
    }

    /// La empresa existe y está activa: el bot no registra nada en una empresa suspendida ni inexistente. Solo lee su estado.
    async fn empresa_activa(&self, empresa: EmpresaId) -> Result<(), ErrorChats> {
        match estado_empresa(&self.empresas, empresa).await? {
            EstadoEmpresa::Activa => Ok(()),
            EstadoEmpresa::Suspendida => Err(ErrorChats::EmpresaSuspendida),
        }
    }
}

impl<A, E, C, R> ComandosBot for ServicioComandosBot<A, E, C, R>
where
    A: CargarChat
        + GuardarCambio
        + ReconocerEntrante
        + GuardarEntrante
        + GuardarMensajeDelBot
        + GuardarCalificacion
        + ColaDeSalida,
    E: ConsultaEmpresa,
    C: ContactosDelChat,
    R: Reloj,
{
    /// Valida el mensaje; con [`ReconocerEntrante::reconocer`] mira si la línea existe y si el mensaje ya estaba (si estaba,
    /// responde lo mismo sin tocar nada ni llamar a contactos); busca o crea el contacto con [`ContactosDelChat`] y guarda
    /// con [`GuardarEntrante`], que resuelve en la base el chat abierto y la carrera con otro igual.
    async fn recibir_mensaje(
        &self,
        empresa: EmpresaId,
        d: EntranteDelBot,
    ) -> Result<EntranteRegistrado, ErrorChats> {
        self.empresa_activa(empresa).await?;
        let linea = TelefonoDeLinea::nuevo(&d.telefono_linea)?;
        let tema = d
            .tema
            .as_deref()
            .map(Tema::desde_texto)
            .transpose()?
            .unwrap_or(Tema::Cliente);
        let mensaje = MensajeNuevo::nuevo(
            &d.tipo,
            d.contenido.as_deref(),
            &d.id_externo,
            d.enviado_en,
            self.reloj.ahora(),
        )?;
        let reconocido = self
            .almacen
            .reconocer(empresa, &linea, &mensaje.id_externo)
            .await?;
        if let Some((conversacion, mensaje)) = reconocido.existente {
            return Ok(EntranteRegistrado {
                conversacion,
                mensaje,
                duplicado: true,
                chat_nuevo: false,
            });
        }
        let linea = reconocido.linea.ok_or(ErrorChats::LineaNoExiste)?;
        let contacto = self
            .contactos
            .buscar_o_crear(empresa, &d.telefono_contacto)
            .await?;
        let a_guardar = EntranteAGuardar {
            linea,
            contacto: contacto.id,
            contacto_nombre: contacto.nombre,
            contacto_telefono: contacto.telefono,
            tema,
            mensaje,
        };
        Ok(self
            .almacen
            .guardar_entrante(&Autor::sistema(), empresa, &a_guardar)
            .await?)
    }

    /// Valida el mensaje y lo guarda con [`GuardarMensajeDelBot`]; es un hecho que ya ocurrió, así que se registra en
    /// cualquier estado del chat (menos si no existe).
    async fn registrar_mensaje_del_bot(
        &self,
        empresa: EmpresaId,
        chat: ConversacionId,
        d: MensajeDelBot,
    ) -> Result<(MensajeId, bool), ErrorChats> {
        self.empresa_activa(empresa).await?;
        let mensaje = MensajeNuevo::nuevo(
            &d.tipo,
            d.contenido.as_deref(),
            &d.id_externo,
            d.enviado_en,
            self.reloj.ahora(),
        )?;
        Ok(self
            .almacen
            .guardar_mensaje_del_bot(&Autor::sistema(), empresa, chat, &mensaje)
            .await?)
    }

    /// Valida el motivo y el resumen; [`conversaciones_domain::Conversacion::pedir_pase`] solo deja pasar desde `bot`; guarda con
    /// [`GuardarCambio`] y su pase a la cola.
    async fn pedir_pase(
        &self,
        empresa: EmpresaId,
        chat: ConversacionId,
        d: PedirPaseDelBot,
    ) -> Result<ChatEstadoVista, ErrorChats> {
        self.empresa_activa(empresa).await?;
        let motivo = MotivoDePase::nuevo(&d.motivo)?;
        let resumen = d.resumen.as_deref().map(ResumenDePase::nuevo).transpose()?;
        let mut cargado = self
            .almacen
            .cargar(empresa, chat)
            .await?
            .ok_or(ErrorChats::NoExiste)?;
        let cambio = cargado.conversacion.pedir_pase(motivo, resumen)?;
        let version = self
            .almacen
            .guardar_cambio(&Autor::sistema(), empresa, &cargado.conversacion, &cambio)
            .await?;
        Ok(ChatEstadoVista {
            id: chat,
            estado: cargado.conversacion.estado(),
            asesor: cargado.conversacion.asesor(),
            motivo_cierre: cargado.conversacion.motivo_cierre(),
            version,
        })
    }

    /// Valida la temperatura y la razón con [`NuevaCalificacion::nuevo`] y las guarda con [`GuardarCalificacion`].
    async fn calificar(
        &self,
        empresa: EmpresaId,
        chat: ConversacionId,
        temperatura: &str,
        razon: &str,
    ) -> Result<(), ErrorChats> {
        self.empresa_activa(empresa).await?;
        let calificacion = NuevaCalificacion::nuevo(temperatura, razon)?;
        Ok(self
            .almacen
            .guardar_calificacion(&Autor::sistema(), empresa, chat, &calificacion)
            .await?)
    }

    /// El tope de mensajes se acota entre 1 y [`LOTE_MAXIMO`] (sin valor, [`LOTE_POR_DEFECTO`]) y se arrienda con
    /// [`ColaDeSalida::arrendar`].
    async fn arrendar_salida(
        &self,
        empresa: EmpresaId,
        limite: Option<u16>,
    ) -> Result<Vec<MensajeParaEnviar>, ErrorChats> {
        self.empresa_activa(empresa).await?;
        let limite = limite.unwrap_or(LOTE_POR_DEFECTO).clamp(1, LOTE_MAXIMO);
        Ok(self.almacen.arrendar(&Autor::sistema(), empresa, limite).await?)
    }

    /// Valida el estado y el `id_externo` y confirma con [`ColaDeSalida::confirmar`], que solo avanza el estado.
    async fn confirmar_entrega(
        &self,
        empresa: EmpresaId,
        mensaje: MensajeId,
        estado: &str,
        id_externo: Option<&str>,
    ) -> Result<Entrega, ErrorChats> {
        self.empresa_activa(empresa).await?;
        let estado = EstadoEntrega::desde_texto(estado).map_err(|e| ErrorDato::nuevo("estado", e.motivo))?;
        let id_externo = id_externo.map(IdExterno::nuevo).transpose()?;
        let confirmacion = ConfirmacionDeEntrega {
            estado: a_la_api(estado),
            id_externo: id_externo.map(|i| i.como_texto().to_owned()),
        };
        Ok(self
            .almacen
            .confirmar(&Autor::sistema(), empresa, mensaje, &confirmacion)
            .await?)
    }
}

impl<A, E, C, R> SalidaDeMensajes for ServicioComandosBot<A, E, C, R>
where
    A: CargarChat
        + GuardarCambio
        + ReconocerEntrante
        + GuardarEntrante
        + GuardarMensajeDelBot
        + GuardarCalificacion
        + ColaDeSalida,
    E: ConsultaEmpresa,
    C: ContactosDelChat,
    R: Reloj,
{
    /// Es [`ComandosBot::arrendar_salida`] con el error de la API pública.
    async fn arrendar(&self, empresa: EmpresaId, limite: u16) -> Result<Vec<MensajeParaEnviar>, ErrorSalida> {
        Ok(self.arrendar_salida(empresa, Some(limite)).await?)
    }

    /// Es [`ComandosBot::confirmar_entrega`] con el estado de la API pública y el error de la API pública.
    async fn confirmar(
        &self,
        empresa: EmpresaId,
        mensaje: MensajeId,
        confirmacion: ConfirmacionDeEntrega,
    ) -> Result<Entrega, ErrorSalida> {
        let estado = al_dominio(confirmacion.estado).codigo();
        Ok(self
            .confirmar_entrega(empresa, mensaje, estado, confirmacion.id_externo.as_deref())
            .await?)
    }
}
