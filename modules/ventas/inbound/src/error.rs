//! Lo que comparten los handlers de los dos lados: la traducción del error del caso de uso a HTTP.

use plataforma::http::ErrorHttp;
use ventas_application::{ErrorServicioVentas, ErrorVentas};

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español. Lo ajeno (o de una marca que no se ve) es 404.
pub(crate) fn a_http(e: ErrorServicioVentas) -> ErrorHttp {
    match e {
        ErrorServicioVentas::Dominio(d) => del_dominio(d),
        ErrorServicioVentas::EmpresaNoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorServicioVentas::EmpresaSuspendida => ErrorHttp::conflicto(
            "empresa_suspendida",
            "La empresa está suspendida: reactívala para hacer cambios.",
        ),
        ErrorServicioVentas::NoExiste(_) => {
            ErrorHttp::no_existe("Eso no existe en las ventas de la empresa.")
        }
        ErrorServicioVentas::OperacionRepetida => ErrorHttp::conflicto(
            "operacion_repetida",
            "Esa operación ya se registró: no se cobra dos veces.",
        ),
        ErrorServicioVentas::CambioAjeno(_) => ErrorHttp::conflicto(
            "cambio_ajeno",
            "Otra persona lo cambió mientras lo editabas: vuelve a cargarlo y revisa antes de guardar.",
        ),
        ErrorServicioVentas::YaIngreso => ErrorHttp::conflicto(
            "ya_ingreso",
            "Alguien de este pedido ya ingresó: deshaz su llegada antes de anularlo.",
        ),
        ErrorServicioVentas::ReferenciaInvalida(que) => {
            ErrorHttp::regla_no_cumplida("referencia_invalida", format!("{que} no es de la empresa."))
        }
        ErrorServicioVentas::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorServicioVentas::SinPersona => ErrorHttp::regla_no_cumplida(
            "sin_persona",
            "Esta acción la hace una persona del equipo de la empresa.",
        ),
        ErrorServicioVentas::CapturasNoDisponibles => ErrorHttp::no_disponible_con(
            "capturas_no_disponibles",
            "Este servicio todavía no guarda capturas de pago: falta configurar dónde guardar archivos.",
        ),
        ErrorServicioVentas::Almacen(a) => a.into(),
    }
}

/// Traduce una regla del dominio: un dato mal escrito es 422 con su campo; una transición o un tope que no se cumple, 409.
fn del_dominio(e: ErrorVentas) -> ErrorHttp {
    match e {
        ErrorVentas::Dato { campo, motivo } => ErrorHttp::dato_invalido(campo, motivo),
        ErrorVentas::MonedaDistinta { .. } => ErrorHttp::dato_invalido("moneda", e.to_string()),
        ErrorVentas::MontoFueraDeRango => ErrorHttp::dato_invalido("monto", e.to_string()),
        ErrorVentas::TransicionInvalida { .. } => ErrorHttp::conflicto("transicion_invalida", e.to_string()),
        ErrorVentas::PagoNoAprobado => ErrorHttp::conflicto("pago_no_aprobado", e.to_string()),
        ErrorVentas::ReembolsoExcedido => ErrorHttp::conflicto("reembolso_excedido", e.to_string()),
        ErrorVentas::ReembolsoYaAprobado => ErrorHttp::conflicto("reembolso_ya_aprobado", e.to_string()),
        ErrorVentas::ReembolsoYaRechazado => ErrorHttp::conflicto("reembolso_ya_rechazado", e.to_string()),
        ErrorVentas::AprobadorEsSolicitante => ErrorHttp::prohibido(
            "aprobador_es_solicitante",
            "Quien pidió la devolución no puede aprobarla ni rechazarla: que lo haga otra persona.",
        ),
    }
}
