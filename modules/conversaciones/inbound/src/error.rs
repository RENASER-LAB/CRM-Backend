//! Lo que comparten los handlers de los tres lados (comandos, consultas y administración): la traducción del error del caso de uso a HTTP.

use conversaciones_application::ErrorChats;
use plataforma::http::ErrorHttp;

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español. Lo ajeno es 404 y nunca se explica por qué.
pub(crate) fn a_http(e: ErrorChats) -> ErrorHttp {
    use conversaciones_application::ErrorChats as E;
    match e {
        E::DatoInvalido(d) => ErrorHttp::dato_invalido(d.campo, d.motivo),
        E::Chat(c) => chat_a_http(c),
        E::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        E::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        E::NoExiste => ErrorHttp::no_existe("Eso no existe en la empresa."),
        E::SinPermiso => ErrorHttp::sin_permiso(),
        E::ConflictoVersion => ErrorHttp::conflicto(
            "conflicto_version",
            "El chat cambió desde que lo leíste (otra persona lo tomó, lo pasó o lo resolvió). Vuelve a leerlo.",
        ),
        E::CursorInvalido => {
            ErrorHttp::pedido_mal_formado("El cursor no es válido: usa el que devolvió la página anterior.")
        }
        E::LineaNoExiste => ErrorHttp::dato_invalido(
            "telefono_linea",
            "La empresa no tiene un número de WhatsApp con ese teléfono.",
        ),
        E::YaExiste(campo) => ErrorHttp::conflicto("ya_existe", format!("Ya hay otro con ese {campo}.")),
        E::EnOtraEmpresa(campo) => ErrorHttp::conflicto(
            "ya_existe_en_otra_empresa",
            format!("Ese {campo} ya es de otra empresa."),
        ),
        E::AltaNoDisponible => ErrorHttp::conflicto(
            "alta_no_disponible",
            "No se pudo dar de alta este número o cuenta. Escríbele a soporte.",
        ),
        E::IdExternoRepetido => {
            ErrorHttp::conflicto("id_externo_repetido", "Ese id externo ya es de otro mensaje.")
        }
        E::Almacen(a) => a.into(),
    }
}

/// Traduce por qué el chat no admite lo pedido: lo que no es tuyo es 403 con su código, lo que choca con el estado es 409 y
/// lo que viola una regla del negocio es 422.
fn chat_a_http(e: conversaciones_application::ErrorChat) -> ErrorHttp {
    use conversaciones_application::ErrorChat as C;
    match e {
        C::NoEsSuyo => ErrorHttp::prohibido(
            "no_es_suyo",
            "Este chat no lo tienes tú: solo quien lo tiene puede hacer esto.",
        ),
        C::NoEsElResponsable => ErrorHttp::prohibido(
            "no_es_el_responsable",
            "Este número tiene otro responsable: solo esa persona toma sus chats.",
        ),
        C::YaTomado => ErrorHttp::conflicto("chat_ocupado", "Este chat ya lo tiene otra persona."),
        C::Cerrada => ErrorHttp::conflicto("chat_resuelto", "Este chat ya está resuelto."),
        C::VentanaCerrada => ErrorHttp::regla_no_cumplida(
            "ventana_cerrada",
            "Pasaron más de 24 horas desde el último mensaje de la persona: solo puedes mandar una plantilla.",
        ),
        C::NoEstaFallido => {
            ErrorHttp::conflicto("no_esta_fallido", "Solo se reenvía un mensaje que quedó fallido.")
        }
        C::EstadoInvalido => {
            ErrorHttp::conflicto("estado_invalido", "El chat no está en un estado que admita eso.")
        }
        C::ASiMismo => ErrorHttp::dato_invalido("a", "No puedes pasarte el chat a ti mismo."),
        C::PlantillaNoDisponible => ErrorHttp::regla_no_cumplida(
            "plantilla_no_disponible",
            "Esa plantilla no existe, no está aprobada por Meta o no es de este número.",
        ),
    }
}
