//! Lo que el bot externo registra y pide: mensajes entrantes y suyos, el pase a humano, la calificación y la cola de salida.
//! No hay actor: el bot ya se autenticó con la cuenta de servicio de SU número y todo queda en la auditoría como `sistema`.
//! Cada operación parte de [`ServicioComandosBot::linea_de`]: la empresa y la línea salen de la cuenta, y si la empresa de la
//! ruta no es la de su número, o el chat o el mensaje es de otro número, no existe (404). Toda operación exige además que la
//! empresa exista y esté activa. Cuando Meta envíe directo, usará [`SalidaDeMensajes`] sobre este
//! mismo servicio.

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::ports::inbound::{ComandosBot, EntranteDelBot, MensajeDelBot, PedirPaseDelBot};
use crate::ports::outbound::{
    CargarChat, ColaDeSalida, ConsultaEmpresa, ContactosDelChat, CuentasDelBot, EntranteAGuardar,
    EstadoEmpresa, GuardarCalificacion, GuardarCambio, GuardarEntrante, GuardarMensajeDelBot, LineaDelBot,
    ReconocerEntrante, Reloj,
};
use crate::vista::{ChatEstadoVista, EntranteRegistrado};
use conversaciones_api::{
    ConfirmacionDeEntrega, Entrega, ErrorSalida, LOTE_MAXIMO, LOTE_POR_DEFECTO, MensajeParaEnviar,
    SalidaDeMensajes,
};
use conversaciones_domain::{
    Conversacion, ErrorDato, EstadoEntrega, IdExterno, MensajeNuevo, MotivoDePase, NuevaCalificacion,
    ResumenDePase, Tema,
};
use kernel::{Autor, CanalId, ConversacionId, CuentaBot, EmpresaId, MensajeId};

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

impl<A, E, C, R> ServicioComandosBot<A, E, C, R>
where
    A: CuentasDelBot,
    E: ConsultaEmpresa,
{
    /// El número de esta cuenta de servicio, con [`CuentasDelBot::de_cliente`], y que la empresa de la ruta sea la suyo: una
    /// cuenta que no está en ningún número, o que pide otra empresa, no ve nada (404). Después, que la empresa esté activa.
    async fn linea_de(&self, cuenta: &CuentaBot, empresa: EmpresaId) -> Result<LineaDelBot, ErrorChats> {
        let linea = self
            .almacen
            .de_cliente(&cuenta.cliente)
            .await?
            .filter(|l| l.empresa == empresa)
            .ok_or(ErrorChats::NoExiste)?;
        self.empresa_activa(empresa).await?;
        Ok(linea)
    }
}

/// Que el chat cargado sea de la línea de la cuenta; si es de otro número, no existe para ella.
fn de_la_linea(chat: Conversacion, linea: CanalId) -> Result<Conversacion, ErrorChats> {
    if chat.canal() == linea {
        Ok(chat)
    } else {
        Err(ErrorChats::NoExiste)
    }
}

impl<A, E, C, R> ServicioComandosBot<A, E, C, R>
where
    A: ColaDeSalida,
    E: ConsultaEmpresa,
{
    /// Arrienda de la línea hasta `limite` mensajes (acotado entre 1 y [`LOTE_MAXIMO`]; sin valor, [`LOTE_POR_DEFECTO`]) con
    /// [`ColaDeSalida::arrendar`], sin comprobar la empresa (quien llama ya lo hizo). Lo comparten la API HTTP del bot y
    /// [`SalidaDeMensajes`].
    async fn arrendar_de(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        limite: Option<u16>,
    ) -> Result<Vec<MensajeParaEnviar>, ErrorChats> {
        let limite = limite.unwrap_or(LOTE_POR_DEFECTO).clamp(1, LOTE_MAXIMO);
        Ok(self
            .almacen
            .arrendar(&Autor::sistema(), empresa, linea, limite)
            .await?)
    }

    /// Valida el estado y el `id_externo` y confirma con [`ColaDeSalida::confirmar`] (solo de esa línea), que solo avanza el
    /// estado. Lo comparten la API HTTP del bot y [`SalidaDeMensajes`].
    async fn confirmar_de(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        mensaje: MensajeId,
        estado: &str,
        id_externo: Option<&str>,
    ) -> Result<Entrega, ErrorChats> {
        let estado = EstadoEntrega::desde_texto(estado).map_err(|e| ErrorDato::nuevo("estado", e.motivo))?;
        let id_externo = id_externo.map(IdExterno::nuevo).transpose()?;
        let confirmacion = ConfirmacionDeEntrega {
            estado: a_la_api(estado),
            id_externo: id_externo.map(|i| i.como_texto().to_owned()),
        };
        Ok(self
            .almacen
            .confirmar(&Autor::sistema(), empresa, linea, mensaje, &confirmacion)
            .await?)
    }
}

impl<A, E, C, R> ComandosBot for ServicioComandosBot<A, E, C, R>
where
    A: CargarChat
        + CuentasDelBot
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
    /// Valida el mensaje; con [`ReconocerEntrante::reconocer`] mira si ya estaba en el número de la cuenta (si estaba, responde
    /// lo mismo sin tocar nada ni llamar a contactos); busca o crea el contacto con [`ContactosDelChat`] y guarda con
    /// [`GuardarEntrante`] en la línea de la cuenta, que resuelve en la base el chat abierto y la carrera con otro igual.
    async fn recibir_mensaje(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        d: EntranteDelBot,
    ) -> Result<EntranteRegistrado, ErrorChats> {
        let propia = self.linea_de(cuenta, empresa).await?;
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
        if let Some((conversacion, mensaje)) = self
            .almacen
            .reconocer(empresa, propia.linea, &mensaje.id_externo)
            .await?
        {
            return Ok(EntranteRegistrado {
                conversacion,
                mensaje,
                duplicado: true,
                chat_nuevo: false,
            });
        }
        let contacto = self
            .contactos
            .buscar_o_crear(empresa, &d.telefono_contacto)
            .await?;
        let a_guardar = EntranteAGuardar {
            linea: propia.linea,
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

    /// Valida el mensaje y lo guarda con [`GuardarMensajeDelBot`] en un chat de la línea de la cuenta; es un hecho que ya
    /// ocurrió, así que se registra en cualquier estado del chat (menos si no existe o es de otro número).
    async fn registrar_mensaje_del_bot(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        chat: ConversacionId,
        d: MensajeDelBot,
    ) -> Result<(MensajeId, bool), ErrorChats> {
        let propia = self.linea_de(cuenta, empresa).await?;
        let mensaje = MensajeNuevo::nuevo(
            &d.tipo,
            d.contenido.as_deref(),
            &d.id_externo,
            d.enviado_en,
            self.reloj.ahora(),
        )?;
        Ok(self
            .almacen
            .guardar_mensaje_del_bot(&Autor::sistema(), empresa, propia.linea, chat, &mensaje)
            .await?)
    }

    /// Valida el motivo y el resumen; el chat tiene que ser de la línea de la cuenta ([`de_la_linea`]);
    /// [`Conversacion::pedir_pase`] solo deja pasar desde `bot`; guarda con [`GuardarCambio`] y su pase a la cola.
    async fn pedir_pase(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        chat: ConversacionId,
        d: PedirPaseDelBot,
    ) -> Result<ChatEstadoVista, ErrorChats> {
        let propia = self.linea_de(cuenta, empresa).await?;
        let motivo = MotivoDePase::nuevo(&d.motivo)?;
        let resumen = d.resumen.as_deref().map(ResumenDePase::nuevo).transpose()?;
        let cargado = self
            .almacen
            .cargar(empresa, chat)
            .await?
            .ok_or(ErrorChats::NoExiste)?;
        let mut conversacion = de_la_linea(cargado.conversacion, propia.linea)?;
        let cambio = conversacion.pedir_pase(motivo, resumen)?;
        let version = self
            .almacen
            .guardar_cambio(&Autor::sistema(), empresa, &conversacion, &cambio)
            .await?;
        Ok(ChatEstadoVista {
            id: chat,
            estado: conversacion.estado(),
            asesor: conversacion.asesor(),
            motivo_cierre: conversacion.motivo_cierre(),
            version,
        })
    }

    /// Valida la temperatura y la razón con [`NuevaCalificacion::nuevo`] y las guarda con [`GuardarCalificacion`], solo en un
    /// chat de la línea de la cuenta.
    async fn calificar(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        chat: ConversacionId,
        temperatura: &str,
        razon: &str,
    ) -> Result<(), ErrorChats> {
        let propia = self.linea_de(cuenta, empresa).await?;
        let calificacion = NuevaCalificacion::nuevo(temperatura, razon)?;
        Ok(self
            .almacen
            .guardar_calificacion(&Autor::sistema(), empresa, propia.linea, chat, &calificacion)
            .await?)
    }

    /// Arrienda de la línea de la cuenta con [`Self::arrendar_de`].
    async fn arrendar_salida(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        limite: Option<u16>,
    ) -> Result<Vec<MensajeParaEnviar>, ErrorChats> {
        let propia = self.linea_de(cuenta, empresa).await?;
        self.arrendar_de(empresa, propia.linea, limite).await
    }

    /// Confirma un mensaje de la línea de la cuenta con [`Self::confirmar_de`].
    async fn confirmar_entrega(
        &self,
        cuenta: &CuentaBot,
        empresa: EmpresaId,
        mensaje: MensajeId,
        estado: &str,
        id_externo: Option<&str>,
    ) -> Result<Entrega, ErrorChats> {
        let propia = self.linea_de(cuenta, empresa).await?;
        self.confirmar_de(empresa, propia.linea, mensaje, estado, id_externo)
            .await
    }
}

impl<A, E, C, R> SalidaDeMensajes for ServicioComandosBot<A, E, C, R>
where
    A: ColaDeSalida,
    E: ConsultaEmpresa,
    C: Send + Sync,
    R: Send + Sync,
{
    /// Comprueba la empresa y es [`Self::arrendar_de`] con el error de la API pública. Quien llama (la pieza de Meta) ya sabe de qué línea es.
    async fn arrendar(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        limite: u16,
    ) -> Result<Vec<MensajeParaEnviar>, ErrorSalida> {
        self.empresa_activa(empresa).await?;
        Ok(self.arrendar_de(empresa, linea, Some(limite)).await?)
    }

    /// Es [`Self::confirmar_de`] con el estado de la API pública y el error de la API pública.
    async fn confirmar(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        mensaje: MensajeId,
        confirmacion: ConfirmacionDeEntrega,
    ) -> Result<Entrega, ErrorSalida> {
        self.empresa_activa(empresa).await?;
        let estado = al_dominio(confirmacion.estado).codigo();
        Ok(self
            .confirmar_de(
                empresa,
                linea,
                mensaje,
                estado,
                confirmacion.id_externo.as_deref(),
            )
            .await?)
    }
}
