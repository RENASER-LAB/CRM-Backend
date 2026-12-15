//! Redacción de cada aviso: de los datos del hecho a un correo de texto plano. Los nombres vienen de personas, así que se
//! limpian de caracteres de control antes de ir al asunto o al cuerpo.

use kernel::EmpresaId;
use notificaciones_api::{Aviso, MotivoIaSinCupo};
use notificaciones_domain::{DatosEnvio, ErrorDato, NuevoEnvio};
use time::{OffsetDateTime, UtcOffset};

/// La hora de Lima (UTC-5, sin horario de verano): así se muestran las horas en los correos.
const LIMA: UtcOffset = match UtcOffset::from_hms(-5, 0, 0) {
    Ok(o) => o,
    Err(_) => UtcOffset::UTC,
};

/// Deja el texto en una sola línea: los caracteres de control pasan a espacios y los espacios repetidos se juntan.
fn limpio(texto: &str) -> String {
    texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Escribe una fecha y hora en hora de Lima, como «15/12/2026 a las 16:05 (hora de Lima)». Lo usa [`redactar`].
fn hora_lima(momento: OffsetDateTime) -> String {
    let m = momento.checked_to_offset(LIMA).unwrap_or(momento);
    format!(
        "{:02}/{:02}/{} a las {:02}:{:02} (hora de Lima)",
        m.day(),
        u8::from(m.month()),
        m.year(),
        m.hour(),
        m.minute()
    )
}

/// Redacta el correo del aviso y dice a qué empresa pertenece. La clave se arma con los ids del hecho: el mismo hecho
/// siempre da la misma clave, y por eso encolarlo dos veces no manda dos correos. Lo usa
/// [`super::ServicioComandosNotificaciones`].
pub(super) fn redactar(aviso: &Aviso) -> Result<(EmpresaId, NuevoEnvio), ErrorDato> {
    match aviso {
        Aviso::PersonaAgregadaAEmpresa {
            empresa,
            empresa_nombre,
            usuario,
            correo,
            nombre,
            rol,
        } => {
            let (empresa_nombre, nombre, rol) = (limpio(empresa_nombre), limpio(nombre), limpio(rol));
            let clave = format!("persona-agregada:{empresa}:{usuario}");
            let asunto = format!("Te agregaron a {empresa_nombre} en el CRM de Renaser");
            let cuerpo = format!(
                "Hola {nombre}:\n\nTe agregaron a la empresa {empresa_nombre} en el CRM de Renaser con el rol {rol}.\n\n\
                 Si no esperabas este aviso, avisa a quien administra tu empresa.\n"
            );
            let envio = NuevoEnvio::validar(&DatosEnvio {
                clave: &clave,
                correo,
                nombre: &nombre,
                asunto: &asunto,
                cuerpo: &cuerpo,
            })?;
            Ok((*empresa, envio))
        }
        Aviso::IaSinCupo {
            empresa,
            empresa_nombre,
            usuario,
            correo,
            nombre,
            motivo,
            desde,
            vuelve_en,
        } => {
            let (empresa_nombre, nombre) = (limpio(empresa_nombre), limpio(nombre));
            let clave = format!("ia-sin-cupo:{empresa}:{usuario}:{}", desde.unix_timestamp());
            let (asunto, que_paso, que_hacer) = match motivo {
                MotivoIaSinCupo::SinCupo => (
                    format!("La IA de {empresa_nombre} se quedó sin cupo"),
                    "se acabó el cupo de la suscripción de ChatGPT",
                    "Si necesitan seguir antes, renueven o amplíen la suscripción.",
                ),
                MotivoIaSinCupo::SesionVencida => (
                    format!("La sesión de ChatGPT de {empresa_nombre} venció"),
                    "venció la sesión de la cuenta de ChatGPT",
                    "Para seguir, vuelvan a conectar la cuenta de ChatGPT de la empresa.",
                ),
            };
            let vuelta = vuelve_en
                .map(|v| format!("Vuelve a estar disponible el {}.\n\n", hora_lima(v)))
                .unwrap_or_default();
            let cuerpo = format!(
                "Hola {nombre}:\n\nEl {} {que_paso} de {empresa_nombre}. Mientras tanto, el CRM no genera contenido con \
                 IA para la empresa.\n\n{vuelta}{que_hacer}\n",
                hora_lima(*desde)
            );
            let envio = NuevoEnvio::validar(&DatosEnvio {
                clave: &clave,
                correo,
                nombre: &nombre,
                asunto: &asunto,
                cuerpo: &cuerpo,
            })?;
            Ok((*empresa, envio))
        }
    }
}
