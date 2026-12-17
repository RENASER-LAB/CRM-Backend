//! Lo que comparten los casos de uso de aprobar y publicar: el permiso (con [`Actor::puede`] y [`Acceso::registrar`], 023-R8), las
//! marcas que ve la persona (spec 019), el evento de auditoría (023-R9) y el acotado de los textos que vienen de fuera (023-R21).

use crate::ports::inbound::salida::ErrorSalida;
use crate::ports::outbound::{EstadoDeEmpresa, LeerMarcasVisibles};
use crate::use_cases::marcas_del_actor::marcas_del_actor;
use kernel::{Acceso, Actor, Autor, Cambios, EmpresaId, EventoAuditoria, MarcaId, Permiso};
use serde_json::Value;
use time::Duration;
use uuid::Uuid;

/// Cuánto antes de ahora se acepta una hora pedida como «no pasada»: lo que tarda el pedido en llegar.
pub(crate) const TOLERANCIA_DE_HORA: Duration = Duration::minutes(1);

/// Tope de caracteres de un error o un aviso de la red que se guarda o se muestra.
pub(crate) const MAX_TEXTO_DE_RED: usize = 300;

/// Comprueba `permiso` en la empresa y devuelve si está activa. La empresa que no existe y quien no es de ella reciben
/// `Oculto` (404); quien es de ella sin el permiso, `SinPermiso` (403). Cada negación queda en las trazas.
pub(crate) async fn exigir<E: EstadoDeEmpresa>(
    empresas: &E,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
) -> Result<bool, ErrorSalida> {
    let activa = empresas.esta_activa(empresa).await?.ok_or(ErrorSalida::Oculto)?;
    match actor
        .puede(empresa, permiso, activa)
        .registrar(actor, Some(empresa))
    {
        Acceso::Permitido => Ok(activa),
        Acceso::SinPermiso => Err(ErrorSalida::SinPermiso),
        Acceso::Oculto => Err(ErrorSalida::Oculto),
    }
}

/// Como [`exigir`], para un comando que cambia algo: además la empresa tiene que estar activa (el admin de plataforma pasa el
/// permiso aunque esté suspendida, pero no cambia nada en ella).
pub(crate) async fn exigir_para_cambiar<E: EstadoDeEmpresa>(
    empresas: &E,
    actor: &Actor,
    empresa: EmpresaId,
    permiso: Permiso,
) -> Result<(), ErrorSalida> {
    if exigir(empresas, actor, empresa, permiso).await? {
        Ok(())
    } else {
        Err(ErrorSalida::EmpresaSuspendida)
    }
}

/// Que la persona vea la marca de la pieza; si no, para ella no existe (404, spec 019).
pub(crate) async fn exigir_marca<V: LeerMarcasVisibles>(
    visibles: &V,
    actor: &Actor,
    empresa: EmpresaId,
    marca: MarcaId,
) -> Result<(), ErrorSalida> {
    let marcas = marcas_del_actor(visibles, actor, empresa).await?;
    if marcas.permite(marca) {
        Ok(())
    } else {
        Err(ErrorSalida::NoExiste)
    }
}

/// El evento de auditoría de un comando: `accion` sobre `entidad` con lo de antes y lo de después. `antes` y `despues` los arma
/// el caso de uso con estados, horas e ids, nunca textos completos ni datos personales.
pub(crate) fn evento(
    empresa: EmpresaId,
    autor: Autor,
    accion: &'static str,
    entidad: &'static str,
    id: Uuid,
    antes: Value,
    despues: Value,
) -> EventoAuditoria {
    let e = EventoAuditoria::nuevo(empresa, autor, accion, entidad).sobre(id);
    match Cambios::nuevo(antes, despues) {
        Ok(c) => e.con_cambios(c),
        Err(_) => e,
    }
}

/// Un texto que viene de la red (un error o un aviso) como dato no confiable: sin caracteres de control y con tope.
pub(crate) fn acotar(texto: &str) -> String {
    texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_TEXTO_DE_RED)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    // Seguridad: 023-R21 — el texto de la red no se interpreta: se acota y se le quitan los controles.
    #[test]
    fn el_texto_de_la_red_se_acota_y_pierde_los_controles() {
        assert_eq!(acotar("falló\n\u{1b}[31mrojo"), "falló  [31mrojo");
        assert_eq!(acotar(&"x".repeat(1000)).chars().count(), MAX_TEXTO_DE_RED);
    }
}
