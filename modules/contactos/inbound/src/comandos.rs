//! Handlers de los comandos de contactos (`POST` y `PATCH`): cada uno llama a un caso de uso de [`ComandosContactos`].

use crate::dto::{
    AgregarIdentidadDto, ConsentimientoDto, ContactoDto, CrearDto, EditarDto, RegistrarConsentimientoDto,
    VersionDto,
};
use crate::error::a_http;
use crate::ids;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use contactos_application::ComandosContactos;
use contactos_domain::IdentidadId;
use kernel::EmpresaId;
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// `POST …/contactos`: crea el contacto con [`ComandosContactos::crear`] y responde 201 con `Location`. Un teléfono, correo o
/// id de WhatsApp que ya existe es 409 `ya_existe`.
pub(crate) async fn crear<C: ComandosContactos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let c = comandos
        .crear(&actor, EmpresaId::desde(empresa), d.into())
        .await
        .map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/contactos/{}", c.id);
    Ok((
        StatusCode::CREATED,
        [(header::LOCATION, ubicacion)],
        Json(ContactoDto::from(c)),
    ))
}

/// `PATCH …/contactos/{contacto_id}`: cambia el nombre o el documento con [`ComandosContactos::editar`]; exige `version`.
pub(crate) async fn editar<C: ComandosContactos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarDto>,
) -> Result<Json<ContactoDto>, ErrorHttp> {
    let (e, c) = ids(r);
    Ok(Json(
        comandos
            .editar(&actor, e, c, d.into())
            .await
            .map_err(a_http)?
            .into(),
    ))
}

/// `POST …/contactos/{contacto_id}/consentimiento`: agrega una fila al historial con
/// [`ComandosContactos::registrar_consentimiento`] y responde 201 con lo registrado.
pub(crate) async fn registrar_consentimiento<C: ComandosContactos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<RegistrarConsentimientoDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (e, c) = ids(r);
    let k = comandos
        .registrar_consentimiento(&actor, e, c, d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(ConsentimientoDto::from(k))))
}

/// `POST …/contactos/{contacto_id}/identidades`: suma un teléfono, correo o id de WhatsApp con
/// [`ComandosContactos::agregar_identidad`]; exige `version` y responde 201 con el contacto ya con la identidad nueva. Un valor
/// que ya existe en la empresa es 409 `ya_existe`.
pub(crate) async fn agregar_identidad<C: ComandosContactos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida(r): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<AgregarIdentidadDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (e, c) = ids(r);
    let contacto = comandos
        .agregar_identidad(&actor, e, c, d.into())
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(ContactoDto::from(contacto))))
}

/// `DELETE …/contactos/{contacto_id}/identidades/{identidad_id}?version=N`: quita la identidad con
/// [`ComandosContactos::quitar_identidad`] y responde 200 con el contacto como quedó. La última no se quita (422
/// `ultima_identidad`).
pub(crate) async fn quitar_identidad<C: ComandosContactos>(
    State(comandos): State<Arc<C>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, contacto, identidad)): RutaValida<(Uuid, Uuid, Uuid)>,
    ConsultaValida(v): ConsultaValida<VersionDto>,
) -> Result<Json<ContactoDto>, ErrorHttp> {
    let (e, c) = ids((empresa, contacto));
    let actualizado = comandos
        .quitar_identidad(&actor, e, c, IdentidadId::desde(identidad), v.version())
        .await
        .map_err(a_http)?;
    Ok(Json(actualizado.into()))
}
