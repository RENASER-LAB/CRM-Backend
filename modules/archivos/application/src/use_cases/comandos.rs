//! El comando de archivos: guardar. Valida con el dominio, calcula la huella, deja los bytes en el almacén y por último
//! el registro en la base, así que un fallo a medias deja a lo sumo bytes sin registro (que el reintento reutiliza) y
//! nunca un registro sin bytes.

use crate::ports::outbound::{CalcularHuella, ErrorGuardar, GuardarBytes, GuardarRegistro};
use archivos_api::{ArchivoId, ErrorGuardarArchivo, GuardarArchivo};
use archivos_domain::{Huella, NuevoArchivo};
use kernel::EmpresaId;
use std::num::NonZeroU64;
use uuid::Uuid;

/// Qué pasó con un archivo que se pidió guardar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guardado {
    pub id: ArchivoId,
    /// `false` si ya estaba de antes con ese mismo contenido: no se duplicó nada.
    pub nuevo: bool,
}

/// Los comandos, genéricos sobre sus tres puertos (DIP): en producción PostgreSQL y el disco local; en pruebas, dobles.
pub struct ServicioComandosArchivos<H, R, B> {
    huellas: H,
    registro: R,
    almacen: B,
    max_bytes: NonZeroU64,
}

impl<H, R, B> ServicioComandosArchivos<H, R, B>
where
    H: CalcularHuella,
    R: GuardarRegistro,
    B: GuardarBytes,
{
    /// `max_bytes` es el tope por archivo: lo pone quien arma el servicio (la configuración), no el dominio.
    pub fn nuevo(huellas: H, registro: R, almacen: B, max_bytes: NonZeroU64) -> Self {
        Self {
            huellas,
            registro,
            almacen,
            max_bytes,
        }
    }

    /// Lo mismo que [`GuardarArchivo::guardar`] pero diciendo si el archivo era nuevo. Valida con [`NuevoArchivo::validar`],
    /// calcula la huella con [`CalcularHuella`], deja los bytes con [`GuardarBytes`] y registra con [`GuardarRegistro`],
    /// cada paso en su propia transacción o escritura corta (ARCH-06).
    pub async fn guardar_con_detalle(
        &self,
        empresa: EmpresaId,
        bytes: &[u8],
        tipo_mime: &str,
        subido_por: Option<Uuid>,
    ) -> Result<Guardado, ErrorGuardarArchivo> {
        let nuevo = NuevoArchivo::validar(tipo_mime, bytes.len(), self.max_bytes.get(), subido_por)
            .map_err(|e| ErrorGuardarArchivo::Invalido(e.to_string()))?;
        let huella = self.huellas.huella_de(bytes).await?;
        let ruta = self.almacen.guardar(empresa, &huella, bytes).await?;
        let registrado = self.registro.registrar(empresa, &nuevo, &huella, &ruta).await;
        let registrado = match registrado {
            Ok(r) => r,
            Err(e) => {
                let error = match e {
                    ErrorGuardar::EmpresaNoExiste => ErrorGuardarArchivo::EmpresaNoExiste,
                    ErrorGuardar::PersonaNoExiste => ErrorGuardarArchivo::PersonaNoExiste,
                    // Una base caída se reintenta y el reintento reutiliza los bytes: no se quitan.
                    ErrorGuardar::Almacen(a) => return Err(ErrorGuardarArchivo::Almacen(a)),
                };
                self.quitar_si_quedaron_sin_dueno(empresa, &huella).await;
                return Err(error);
            }
        };
        Ok(Guardado {
            id: ArchivoId::desde(registrado.archivo.id().valor()),
            nuevo: registrado.nuevo,
        })
    }
}

impl<H, R, B> ServicioComandosArchivos<H, R, B>
where
    R: GuardarRegistro,
    B: GuardarBytes,
{
    /// Tras un guardado que la base rechazó para siempre (empresa o persona inexistente): quita los bytes que acaba de dejar
    /// el almacén, salvo que otro registro de la empresa ya use esa huella (el mismo contenido guardado antes o a la vez). Si
    /// no se puede saber o quitar, los bytes quedan: es basura sin registro y el próximo guardado válido los reutiliza.
    async fn quitar_si_quedaron_sin_dueno(&self, empresa: EmpresaId, huella: &Huella) {
        if matches!(self.registro.hay_registro(empresa, huella).await, Ok(false)) {
            let _ = self.almacen.quitar(empresa, huella).await;
        }
    }
}

impl<H, R, B> GuardarArchivo for ServicioComandosArchivos<H, R, B>
where
    H: CalcularHuella,
    R: GuardarRegistro,
    B: GuardarBytes,
{
    /// Guarda con [`ServicioComandosArchivos::guardar_con_detalle`] y devuelve solo el id. No comprueba permisos: no hay
    /// actor; el módulo que lo llama ya los comprobó.
    async fn guardar(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo_mime: &str,
        subido_por: Option<Uuid>,
    ) -> Result<ArchivoId, ErrorGuardarArchivo> {
        Ok(self
            .guardar_con_detalle(empresa, &bytes, tipo_mime, subido_por)
            .await?
            .id)
    }
}
