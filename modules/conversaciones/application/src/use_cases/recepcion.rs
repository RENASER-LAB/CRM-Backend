//! Los casos de uso de mensajería sobre el almacén de chats: recibir lo que escribe un contacto ([`RecibirMensajes`]), leer y
//! confirmar la cola de salida ([`SalidaDeMensajes`], para quien envíe por WhatsApp) y, en `encolado.rs`, dejar en la cola de salida
//! una plantilla de otro módulo. Los dos comparten el servicio [`ServicioMensajeria`] y
//! la comprobación de que la empresa exista y esté activa. No hay actor: quien llama ya decidió el permiso y todo queda en la
//! auditoría como `sistema`.

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::entrega::{a_la_api, al_dominio};
use crate::ports::inbound::{EntranteDeContacto, RecibirMensajes};
use crate::ports::outbound::{
    ColaDeSalida, ConsultaEmpresa, ContactosDelChat, EntranteAGuardar, EstadoEmpresa, ExisteLinea,
    GuardarEntrante, ReconocerEntrante, Reloj,
};
use crate::vista::EntranteRegistrado;
use conversaciones_api::{
    ConfirmacionDeEntrega, Entrega, ErrorSalida, LOTE_MAXIMO, LOTE_POR_DEFECTO, MensajeParaEnviar,
    SalidaDeMensajes,
};
use conversaciones_domain::{ErrorDato, EstadoEntrega, IdExterno, MensajeNuevo, Tema};
use kernel::{Autor, CanalId, EmpresaId, MensajeId};

/// Los casos de uso de mensajería, genéricos sobre el almacén, la consulta a empresas, los contactos y el reloj (DIP).
pub struct ServicioMensajeria<A, E, C, R> {
    pub(super) almacen: A,
    pub(super) empresas: E,
    pub(super) contactos: C,
    reloj: R,
}

impl<A, E, C, R> ServicioMensajeria<A, E, C, R>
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

    /// La empresa existe y está activa: no se registra nada en una empresa suspendida ni inexistente. Solo lee su estado.
    pub(super) async fn empresa_activa(&self, empresa: EmpresaId) -> Result<(), ErrorChats> {
        match estado_empresa(&self.empresas, empresa).await? {
            EstadoEmpresa::Activa => Ok(()),
            EstadoEmpresa::Suspendida => Err(ErrorChats::EmpresaSuspendida),
        }
    }
}

impl<A, E, C, R> RecibirMensajes for ServicioMensajeria<A, E, C, R>
where
    A: ExisteLinea + ReconocerEntrante + GuardarEntrante,
    E: ConsultaEmpresa,
    C: ContactosDelChat,
    R: Reloj,
{
    /// Comprueba la empresa, valida el mensaje y que el número sea una línea de WhatsApp de la empresa ([`ExisteLinea`]: si no,
    /// [`ErrorChats::LineaNoExiste`] y no se crea nada, ni el contacto); con [`ReconocerEntrante::reconocer`] mira si ya estaba en el
    /// número (si estaba, responde lo mismo sin tocar nada ni llamar a contactos); busca o crea el contacto con [`ContactosDelChat`]
    /// y guarda con [`GuardarEntrante`], que resuelve en la base el chat abierto y la carrera con otro igual.
    async fn recibir_mensaje(
        &self,
        empresa: EmpresaId,
        linea: CanalId,
        d: EntranteDeContacto,
    ) -> Result<EntranteRegistrado, ErrorChats> {
        self.empresa_activa(empresa).await?;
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
        if !self.almacen.existe_linea(empresa, linea).await? {
            return Err(ErrorChats::LineaNoExiste);
        }
        if let Some((conversacion, mensaje)) = self
            .almacen
            .reconocer(empresa, linea, &mensaje.id_externo)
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
}

impl<A, E, C, R> ServicioMensajeria<A, E, C, R>
where
    A: ColaDeSalida,
    E: ConsultaEmpresa,
{
    /// Arrienda de la línea hasta `limite` mensajes (acotado entre 1 y [`LOTE_MAXIMO`]; sin valor, [`LOTE_POR_DEFECTO`]) con
    /// [`ColaDeSalida::arrendar`], sin comprobar la empresa (quien llama ya lo hizo). Lo usa [`SalidaDeMensajes`].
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
    /// estado. Lo usa [`SalidaDeMensajes`].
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

impl<A, E, C, R> SalidaDeMensajes for ServicioMensajeria<A, E, C, R>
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
