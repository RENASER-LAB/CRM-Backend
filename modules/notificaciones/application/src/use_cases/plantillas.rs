//! Redacción de cada aviso: de los datos del hecho a un correo de texto plano. Los nombres vienen de personas, así que se
//! limpian de caracteres de control antes de ir al asunto o al cuerpo.

use kernel::EmpresaId;
use notificaciones_api::Aviso;
use notificaciones_domain::{DatosEnvio, ErrorDato, NuevoEnvio};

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
    }
}
