//! Redacción de cada aviso: de los datos del hecho a un correo de texto plano. Los nombres vienen de personas, así que se
//! limpian de caracteres de control antes de ir al asunto o al cuerpo.

use kernel::{EmpresaId, UsuarioId};
use notificaciones_api::{Aviso, MotivoIaSinCupo};
use notificaciones_domain::{DatosEnvio, ErrorDato, NuevoEnvio};
use time::{OffsetDateTime, UtcOffset};

/// La hora de Lima (UTC-5, sin horario de verano): así se muestran las horas en los correos.
/// `from_hms(-5, 0, 0)` siempre es válido; el respaldo a UTC solo existe para no usar `unwrap` en una `const`.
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
    // Solo falla fuera de los años -9999 a 9999, que no se dan en un aviso real.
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

/// Redacta el correo del aviso y dice a qué empresa pertenece: elige la redacción de cada tipo de aviso
/// ([`persona_agregada`], [`ia_sin_cupo`] o [`invitacion_a_empresa`]). La clave se arma con los ids del hecho: el mismo hecho siempre da la misma
/// clave, y por eso encolarlo dos veces no manda dos correos. Lo usa [`super::ServicioComandosNotificaciones`].
pub(super) fn redactar(aviso: &Aviso) -> Result<(EmpresaId, NuevoEnvio), ErrorDato> {
    let (empresa, correo, correo_listo) = match aviso {
        Aviso::PersonaAgregadaAEmpresa {
            empresa,
            empresa_nombre,
            usuario,
            correo,
            nombre,
            rol,
        } => (
            empresa,
            correo,
            persona_agregada(*empresa, empresa_nombre, *usuario, nombre, rol),
        ),
        Aviso::IaSinCupo {
            empresa,
            empresa_nombre,
            usuario,
            correo,
            nombre,
            motivo,
            desde,
            vuelve_en,
        } => (
            empresa,
            correo,
            ia_sin_cupo(
                *empresa,
                empresa_nombre,
                *usuario,
                nombre,
                *motivo,
                *desde,
                *vuelve_en,
            ),
        ),
        Aviso::InvitacionAEmpresa {
            empresa,
            empresa_nombre,
            invitacion,
            envio,
            correo,
            nombre,
            rol,
            enlace,
            vence_en,
        } => (
            empresa,
            correo,
            invitacion_a_empresa(
                *empresa,
                empresa_nombre,
                invitacion,
                *envio,
                nombre,
                rol,
                enlace,
                *vence_en,
            ),
        ),
    };
    let envio = NuevoEnvio::validar(&DatosEnvio {
        clave: &correo_listo.clave,
        correo,
        nombre: &correo_listo.nombre,
        asunto: &correo_listo.asunto,
        cuerpo: &correo_listo.cuerpo,
    })?;
    Ok((*empresa, envio))
}

/// Un correo ya redactado, antes de validarlo con [`NuevoEnvio::validar`] en [`redactar`].
struct Redactado {
    clave: String,
    nombre: String,
    asunto: String,
    cuerpo: String,
}

/// Redacta el aviso a la persona que agregaron a una empresa. Los nombres pasan por [`limpio`].
fn persona_agregada(
    empresa: EmpresaId,
    empresa_nombre: &str,
    usuario: UsuarioId,
    nombre: &str,
    rol: &str,
) -> Redactado {
    let (empresa_nombre, nombre, rol) = (limpio(empresa_nombre), limpio(nombre), limpio(rol));
    Redactado {
        clave: format!("persona-agregada:{empresa}:{usuario}"),
        asunto: format!("Te agregaron a {empresa_nombre} en el CRM de Renaser"),
        cuerpo: format!(
            "Hola {nombre}:\n\nTe agregaron a la empresa {empresa_nombre} en el CRM de Renaser con el rol {rol}.\n\n\
             Si no esperabas este aviso, avisa a quien administra tu empresa.\n"
        ),
        nombre,
    }
}

/// Redacta el aviso de IA sin cupo (spec 014). La clave lleva `desde` en segundos: dos cortes en el mismo segundo
/// cuentan como uno. Las horas van con [`hora_lima`] y los nombres pasan por [`limpio`].
fn ia_sin_cupo(
    empresa: EmpresaId,
    empresa_nombre: &str,
    usuario: UsuarioId,
    nombre: &str,
    motivo: MotivoIaSinCupo,
    desde: OffsetDateTime,
    vuelve_en: Option<OffsetDateTime>,
) -> Redactado {
    let (empresa_nombre, nombre) = (limpio(empresa_nombre), limpio(nombre));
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
    Redactado {
        clave: format!("ia-sin-cupo:{empresa}:{usuario}:{}", desde.unix_timestamp()),
        cuerpo: format!(
            "Hola {nombre}:\n\nEl {} {que_paso} de {empresa_nombre}. Mientras tanto, el CRM no genera contenido con \
             IA para la empresa.\n\n{vuelta}{que_hacer}\n",
            hora_lima(desde)
        ),
        asunto,
        nombre,
    }
}

/// Redacta la invitación a una empresa (spec 013, pieza B): quién la manda, con qué rol y el enlace de un solo uso, que vence a
/// la hora de Lima de `vence_en`. La clave lleva el id de la invitación y el número de envío: encolar el mismo envío dos veces
/// no manda dos correos y un reenvío sí. Los nombres pasan por [`limpio`]; el enlace también (sin espacios ni controles).
#[allow(clippy::too_many_arguments)]
fn invitacion_a_empresa(
    empresa: EmpresaId,
    empresa_nombre: &str,
    invitacion: &str,
    envio: u32,
    nombre: &str,
    rol: &str,
    enlace: &str,
    vence_en: OffsetDateTime,
) -> Redactado {
    let (empresa_nombre, nombre, rol) = (limpio(empresa_nombre), limpio(nombre), limpio(rol));
    let enlace: String = enlace
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .collect();
    Redactado {
        clave: format!("invitacion:{empresa}:{}:{envio}", limpio(invitacion)),
        asunto: format!("Te invitaron a {empresa_nombre} en el CRM de Renaser"),
        cuerpo: format!(
            "Hola {nombre}:\n\nTe invitaron a la empresa {empresa_nombre} en el CRM de Renaser con el rol {rol}.\n\n\
             Para aceptar la invitación, abre este enlace con el mismo correo en el que recibiste este mensaje:\n\n{enlace}\n\n\
             El enlace sirve una sola vez y vence el {}. Si entras con contraseña, Keycloak también te manda un correo \
             para que pongas tu contraseña y tu segundo factor.\n\n\
             Si no esperabas esta invitación, ignora este correo.\n",
            hora_lima(vence_en)
        ),
        nombre,
    }
}
