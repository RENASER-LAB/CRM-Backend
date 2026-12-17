//! Los casos de uso de mensajería sobre el almacén de chats: recibir lo que escribe un contacto ([`RecibirMensajes`]) y, en
//! `encolado.rs`, dejar en la cola de salida una plantilla de otro módulo. Los dos comparten el servicio [`ServicioMensajeria`] y
//! la comprobación de que la empresa exista y esté activa. No hay actor: quien llama ya decidió el permiso y todo queda en la
//! auditoría como `sistema`.

use super::acceso::estado_empresa;
use super::error::ErrorChats;
use crate::ports::inbound::{EntranteDeContacto, RecibirMensajes};
use crate::ports::outbound::{
    ConsultaEmpresa, ContactosDelChat, EntranteAGuardar, EstadoEmpresa, GuardarEntrante, ReconocerEntrante,
    Reloj,
};
use crate::vista::EntranteRegistrado;
use conversaciones_domain::{MensajeNuevo, Tema};
use kernel::{Autor, CanalId, EmpresaId};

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
    A: ReconocerEntrante + GuardarEntrante,
    E: ConsultaEmpresa,
    C: ContactosDelChat,
    R: Reloj,
{
    /// Comprueba la empresa y valida el mensaje; con [`ReconocerEntrante::reconocer`] mira si ya estaba en el número (si estaba,
    /// responde lo mismo sin tocar nada ni llamar a contactos); busca o crea el contacto con [`ContactosDelChat`] y guarda con
    /// [`GuardarEntrante`], que resuelve en la base el chat abierto y la carrera con otro igual. Un número que no es de la
    /// empresa lo rechaza la base (clave foránea) y sale como [`ErrorChats::LineaNoExiste`].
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
