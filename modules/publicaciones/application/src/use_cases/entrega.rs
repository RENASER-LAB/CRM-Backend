//! La entrega: con el borrador completo en memoria, el arnés crea la publicación en borrador por el dominio, guarda cada
//! imagen en el módulo de archivos, se la asigna a su lámina y la deja por aprobar. Es lo único que escribe, y lo hace en
//! nombre de quien pidió: cada guardado lleva auditoría con actor «ia», esa persona y el paso (`herramienta`). Nunca
//! aprueba ni publica: no existe un puerto para eso. Es reanudable: si la publicación ya existe en borrador, solo
//! completa lo que falta; si ya está por aprobar, no hace nada. Usa los puertos de escritura y de archivos; la llama `productor`.

use super::borrador::Borrador;
use super::entrada::EntradaTrabajo;
use super::error::ErrorProducir;
use crate::ports::outbound::{
    ActorAuditoria, CargarPublicacion, DatosAuditoria, DejarPorAprobar, ErrorEnviarAprobacion,
    ErrorGuardarLamina, ErrorGuardarPublicacion, GuardarArchivoDeLamina, GuardarImagen, GuardarPublicacion,
    PublicacionId, PublicacionNueva,
};
use kernel::{EmpresaId, MarcaId};
use publicaciones_domain::{Estado, Lamina, Laminas, Publicacion};

/// Los pasos del agente que dejan rastro, tal como se anotan en `auditoria.herramienta`.
const HERRAMIENTA_REDACTAR: &str = "redactar";
const HERRAMIENTA_IMAGEN: &str = "generar_imagen";
const HERRAMIENTA_APROBACION: &str = "dejar_por_aprobar";
/// Tipo con el que se guardan las imágenes del agente.
const PNG: &str = "image/png";

/// La auditoría de un paso del agente: actor «ia», en nombre de quien pidió, con el paso y el id del pedido.
fn auditoria(entrada: &EntradaTrabajo, accion: &str, herramienta: &str) -> DatosAuditoria {
    DatosAuditoria {
        actor: ActorAuditoria::Ia,
        usuario: Some(entrada.solicitado_por),
        accion: accion.to_owned(),
        herramienta: Some(herramienta.to_owned()),
        id_pedido: Some(entrada.id_pedido.clone()),
    }
}

/// Convierte un fallo de guardado en el error del arnés; el almacén caído se distingue para que el trabajo se reintente.
fn guardado(e: impl std::fmt::Display) -> ErrorProducir {
    ErrorProducir::Guardado(e.to_string())
}

/// Con la publicación ya creada por un intento anterior: `false` si ya salió del borrador (otro intento la entregó);
/// `true` si sigue en borrador con el mismo título y texto, y se puede completar. Con otro contenido falla, porque el
/// agente no puede cambiar el texto de un borrador (solo el estado y la imagen): no se mezclan textos viejos con imágenes
/// nuevas.
async fn es_el_mismo_borrador<E: CargarPublicacion>(
    escritura: &E,
    empresa: EmpresaId,
    id: PublicacionId,
    borrador: &Borrador,
) -> Result<bool, ErrorProducir> {
    let Some(cargada) = escritura.cargar(empresa, id).await? else {
        return Err(guardado("el borrador existente no se pudo cargar"));
    };
    let p = &cargada.publicacion;
    if p.estado() != Estado::Borrador {
        return Ok(false);
    }
    if p.titulo() == borrador.titulo.trim() && p.texto() == borrador.texto.trim() {
        Ok(true)
    } else {
        Err(guardado("ya existe un borrador con otro texto para este pedido"))
    }
}

/// Entrega el borrador: construye la publicación con el dominio, la guarda en borrador, guarda y asigna cada imagen y la
/// deja por aprobar. Devuelve `Ok` también si otro intento ya la dejó por aprobar.
pub(super) async fn entregar<E, A>(
    escritura: &E,
    archivos: &A,
    empresa: EmpresaId,
    entrada: &EntradaTrabajo,
    borrador: &Borrador,
) -> Result<(), ErrorProducir>
where
    E: GuardarPublicacion + CargarPublicacion + GuardarArchivoDeLamina + DejarPorAprobar,
    A: GuardarImagen,
{
    let laminas = borrador
        .laminas
        .iter()
        .zip(1u16..)
        .map(|(l, orden)| Lamina::nueva(orden, l.titulo.as_deref()))
        .collect::<Result<Vec<_>, _>>()?;
    let publicacion = Publicacion::nueva_borrador(
        borrador.formato,
        borrador.proporcion,
        &borrador.titulo,
        &borrador.texto,
        borrador.hashtags.clone(),
        Laminas::nuevas(laminas)?,
        &borrador.regla_laminas,
    )?;
    let id = PublicacionId::desde(entrada.publicacion);
    let nueva = escritura
        .guardar(&PublicacionNueva {
            id,
            empresa,
            marca: MarcaId::desde(entrada.marca),
            autor: entrada.solicitado_por,
            campana: None,
            publicacion,
            auditoria: Some(auditoria(entrada, "crear_borrador", HERRAMIENTA_REDACTAR)),
            avisos: borrador.avisos.clone(),
        })
        .await
        .map_err(|e| match e {
            ErrorGuardarPublicacion::Almacen(a) => ErrorProducir::Almacen(a),
            otro => guardado(otro),
        })?;
    if !nueva && !es_el_mismo_borrador(escritura, empresa, id, borrador).await? {
        return Ok(());
    }
    let aud_imagen = auditoria(entrada, "asignar_imagen", HERRAMIENTA_IMAGEN);
    for (lamina, orden) in borrador.laminas.iter().zip(1u16..) {
        let archivo = archivos
            .guardar(empresa, lamina.png.clone(), PNG, Some(entrada.solicitado_por))
            .await?;
        match escritura
            .asignar(empresa, id, orden, archivo, Some(&aud_imagen))
            .await
        {
            Ok(()) => {}
            // Ya salió del borrador: otro intento la entregó completa.
            Err(ErrorGuardarLamina::NoEsBorrador) => return Ok(()),
            Err(ErrorGuardarLamina::Almacen(a)) => return Err(ErrorProducir::Almacen(a)),
            Err(otro) => return Err(guardado(otro)),
        }
    }
    let aud_final = auditoria(entrada, "enviar_a_aprobacion", HERRAMIENTA_APROBACION);
    match escritura.dejar_por_aprobar(empresa, id, Some(&aud_final)).await {
        Ok(()) => Ok(()),
        Err(ErrorEnviarAprobacion::Almacen(a)) => Err(ErrorProducir::Almacen(a)),
        Err(otro) => Err(guardado(otro)),
    }
}
