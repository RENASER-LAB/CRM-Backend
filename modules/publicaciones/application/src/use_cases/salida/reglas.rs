//! Cambiar qué pasa por Coordinación (023-R6, P16-A), con el permiso `publicaciones:reglas`: por formato y el interruptor «Revisar
//! todo». Cambiar una regla no mueve lo ya enviado. Si el valor ya coincide, conserva el id del cliente para reconocer repeticiones. Los llama
//! [`super::ServicioSalida`]; guardan por [`GuardarReglasAprobacion`] con su auditoría.

use super::acceso::{evento, exigir_para_cambiar};
use super::servicio::{AlmacenSalida, ServicioSalida};
use crate::ports::inbound::salida::ErrorSalida;
use crate::ports::outbound::EstadoDeEmpresa;
use kernel::{Actor, Autor, EmpresaId, EventoAuditoria, Permiso};
use publicaciones_domain::{ReglasAprobacion, formato_de_pieza};
use serde_json::json;

/// Entidad de auditoría de las reglas (sobre la empresa).
const ENTIDAD_REGLAS: &str = "reglas_aprobacion";

/// Fija si `formato` pasa siempre por Coordinación y devuelve las reglas como quedaron. Un formato desconocido es 422.
pub(super) async fn fijar_formato<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    formato: &str,
    requiere: bool,
) -> Result<ReglasAprobacion, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
{
    exigir_para_cambiar(&s.empresas, actor, empresa, Permiso::PublicacionesReglas).await?;
    let formato = formato_de_pieza(formato).map_err(|_| ErrorSalida::Invalido {
        campo: "formato",
        motivo: "usa carrusel, imagen, flyer, leads o reel".into(),
    })?;
    let reglas = s.almacen.reglas(empresa).await?;
    let antes = reglas.requiere_formato(formato);
    let accion = "fijar_formato";
    if antes == requiere {
        let pedido = EventoAuditoria::nuevo(empresa, Autor::equipo(actor), accion, ENTIDAD_REGLAS)
            .sobre(empresa.valor());
        s.almacen.registrar_sin_cambio(pedido).await?;
        return Ok(reglas);
    }
    let auditoria = evento(
        empresa,
        Autor::equipo(actor),
        accion,
        ENTIDAD_REGLAS,
        empresa.valor(),
        json!({"formato": formato, "requiere": antes}),
        json!({"formato": formato, "requiere": requiere}),
    );
    s.almacen
        .fijar_formato(empresa, formato, requiere, auditoria)
        .await?;
    Ok(s.almacen.reglas(empresa).await?)
}

/// Enciende o apaga «Revisar todo» y devuelve las reglas como quedaron. Al apagarlo vuelven los formatos que había.
pub(super) async fn fijar_revisar_todo<A, E, C, V, R>(
    s: &ServicioSalida<A, E, C, V, R>,
    actor: &Actor,
    empresa: EmpresaId,
    activo: bool,
) -> Result<ReglasAprobacion, ErrorSalida>
where
    A: AlmacenSalida,
    E: EstadoDeEmpresa,
{
    exigir_para_cambiar(&s.empresas, actor, empresa, Permiso::PublicacionesReglas).await?;
    let reglas = s.almacen.reglas(empresa).await?;
    let antes = reglas.revisar_todo();
    let accion = "fijar_revisar_todo";
    if antes == activo {
        let pedido = EventoAuditoria::nuevo(empresa, Autor::equipo(actor), accion, ENTIDAD_REGLAS)
            .sobre(empresa.valor());
        s.almacen.registrar_sin_cambio(pedido).await?;
        return Ok(reglas);
    }
    let auditoria = evento(
        empresa,
        Autor::equipo(actor),
        accion,
        ENTIDAD_REGLAS,
        empresa.valor(),
        json!({"revisar_todo": antes}),
        json!({"revisar_todo": activo}),
    );
    s.almacen.fijar_revisar_todo(empresa, activo, auditoria).await?;
    Ok(s.almacen.reglas(empresa).await?)
}
