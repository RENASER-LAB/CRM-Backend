//! Encolar una plantilla de WhatsApp para otro módulo (`conversaciones_api::EncolarPlantilla`, spec 026). Vive sobre el mismo
//! [`ServicioMensajeria`] porque lo que deja en la cola de salida lo enviará la conexión con WhatsApp (todavía no existe). No hay actor: quien llama ya
//! decidió el permiso, y todo queda en la auditoría como `sistema`.

use super::recepcion::ServicioMensajeria;
use super::error::ErrorChats;
use crate::ports::outbound::{ColaDePlantillas, ConsultaEmpresa, ContactosDelChat, ErrorContacto};
use conversaciones_api::{EncolarPlantilla, ErrorEncolarPlantilla};
use conversaciones_domain::PlantillaAEnviar;
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId, MensajeId};

/// Pasa el error de comprobar la empresa al de la API pública: solo puede ser que no exista, esté suspendida o falle la base.
fn de_empresa(e: ErrorChats) -> ErrorEncolarPlantilla {
    match e {
        ErrorChats::EmpresaNoExiste => ErrorEncolarPlantilla::EmpresaNoExiste,
        ErrorChats::EmpresaSuspendida => ErrorEncolarPlantilla::EmpresaSuspendida,
        ErrorChats::Almacen(a) => ErrorEncolarPlantilla::Almacen(a),
        otro => ErrorEncolarPlantilla::Almacen(ErrorAlmacen::Interno(format!(
            "error inesperado al encolar una plantilla: {otro}"
        ))),
    }
}

/// Pasa el error de buscar o crear el contacto al de la API pública.
fn de_contacto(e: ErrorContacto) -> ErrorEncolarPlantilla {
    match e {
        ErrorContacto::TelefonoInvalido => ErrorEncolarPlantilla::TelefonoInvalido,
        ErrorContacto::EmpresaNoExiste => ErrorEncolarPlantilla::EmpresaNoExiste,
        ErrorContacto::EmpresaSuspendida => ErrorEncolarPlantilla::EmpresaSuspendida,
        ErrorContacto::Almacen(a) => ErrorEncolarPlantilla::Almacen(a),
    }
}

impl<A, E, C, R> EncolarPlantilla for ServicioMensajeria<A, E, C, R>
where
    A: ColaDePlantillas,
    E: ConsultaEmpresa,
    C: ContactosDelChat,
    R: Send + Sync,
{
    /// Comprueba que la empresa exista y esté activa, valida la plantilla ([`PlantillaAEnviar::nuevo`]: un nombre inválido no
    /// puede existir, así que es «no disponible»), elige el número con [`ColaDePlantillas::destino`] (antes de tocar contactos: un
    /// pedido que va a fallar no crea nada), busca o crea el contacto con [`ContactosDelChat`] y lo encola con
    /// [`ColaDePlantillas::encolar`] como `sistema`. Con clave, antes de todo eso mira si ya hay un mensaje con ella
    /// ([`ColaDePlantillas::ya_encolado`]) y lo devuelve; si dos pedidos con la misma clave llegan a la vez, lo resuelve `encolar`.
    async fn encolar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        telefono: &str,
        plantilla: &str,
        variables: Vec<String>,
        clave: Option<&str>,
    ) -> Result<MensajeId, ErrorEncolarPlantilla> {
        self.empresa_activa(empresa).await.map_err(de_empresa)?;
        let plantilla = PlantillaAEnviar::nuevo(plantilla, &variables, clave).map_err(|e| match e.campo {
            "variables" => ErrorEncolarPlantilla::VariablesInvalidas(e.motivo),
            "clave" => ErrorEncolarPlantilla::ClaveInvalida(e.motivo),
            _ => ErrorEncolarPlantilla::PlantillaNoDisponible,
        })?;
        if let Some(clave) = &plantilla.clave
            && let Some(ya) = self.almacen.ya_encolado(empresa, clave).await?
        {
            return Ok(ya);
        }
        let destino = self.almacen.destino(empresa, marca, &plantilla).await?;
        let contacto = self
            .contactos
            .buscar_o_crear(empresa, telefono)
            .await
            .map_err(de_contacto)?;
        self.almacen
            .encolar(&Autor::sistema(), empresa, &destino, &contacto, &plantilla)
            .await
    }
}
