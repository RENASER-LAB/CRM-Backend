//! Handlers de los comandos de eventos (`POST`, `PATCH` y `DELETE`): cada uno llama a un caso de uso de los puertos de entrada.
//! Todo cuelga de una empresa (`/v1/empresas/{empresa_id}/…`) y exige sesión; el permiso y las marcas que se ven los decide el
//! caso de uso. Los cambios de un evento responden el evento completo, leído después con [`ConsultasEventos::evento`].

use crate::dto::{
    AnotarDto, CheckInDto, Creado, CrearEventoDto, EditarEventoDto, EventoRespuesta, FechaDto, GrupoDto,
    InscribirDto, InscripcionCreada, InscritoRespuesta, MAX_GRUPO, OfrecerDto, ResultadoCheckIn,
    ResultadoGrupo, ResultadoOferta,
};
use crate::error::a_http;
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use eventos_api::{FechaEventoId, InscripcionId, ProductoId};
use eventos_application::{
    CheckinHecho, ConsultasEventos, ErrorDeEventos, ErrorEventos, GestionDeEspera, GestionDeEventos,
    GestionDeInscripciones, GestionDePuerta,
};
use kernel::{Actor, ContactoId, EmpresaId};
use plataforma::http::{ActorActual, ErrorHttp, JsonValido, RutaValida};
use std::sync::Arc;
use uuid::Uuid;

/// El estado de las rutas que cambian un evento: los comandos y las consultas, para responder el evento tal como quedó.
pub(crate) type EstadoEventos<G, Q> = (Arc<G>, Arc<Q>);

/// Una regla rota al leer el cuerpo, como error HTTP.
fn regla(e: ErrorEventos) -> ErrorHttp {
    a_http(ErrorDeEventos::Regla(e))
}

/// El evento como quedó, con [`ConsultasEventos::evento`].
async fn evento_actual<Q: ConsultasEventos>(
    consultas: &Q,
    actor: &Actor,
    empresa: EmpresaId,
    producto: ProductoId,
) -> Result<EventoRespuesta, ErrorHttp> {
    Ok(consultas
        .evento(actor, empresa, producto)
        .await
        .map_err(a_http)?
        .into())
}

/// `POST …/eventos`: crea el evento con su producto, su primera fecha y sus 3 recordatorios con
/// [`GestionDeEventos::crear_evento`], y responde 201 con el evento y su `Location`.
pub(crate) async fn crear_evento<G: GestionDeEventos, Q: ConsultasEventos>(
    State((comandos, consultas)): State<EstadoEventos<G, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<CrearEventoDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let empresa_id = EmpresaId::desde(empresa);
    let creado = comandos
        .crear_evento(&actor, empresa_id, d.a_datos().map_err(regla)?)
        .await
        .map_err(a_http)?;
    let ubicacion = format!("/v1/empresas/{empresa}/eventos/{}", creado.producto.valor());
    let evento = evento_actual(consultas.as_ref(), &actor, empresa_id, creado.producto).await?;
    Ok((StatusCode::CREATED, [(header::LOCATION, ubicacion)], Json(evento)))
}

/// `PATCH …/eventos/{p}`: cambia el evento y el nombre o el precio de su producto con [`GestionDeEventos::editar_evento`].
pub(crate) async fn editar_evento<G: GestionDeEventos, Q: ConsultasEventos>(
    State((comandos, consultas)): State<EstadoEventos<G, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<EditarEventoDto>,
) -> Result<Json<EventoRespuesta>, ErrorHttp> {
    let (empresa, producto) = (EmpresaId::desde(empresa), ProductoId::desde(producto));
    comandos
        .editar_evento(&actor, empresa, producto, d.a_cambio().map_err(regla)?)
        .await
        .map_err(a_http)?;
    Ok(Json(
        evento_actual(consultas.as_ref(), &actor, empresa, producto).await?,
    ))
}

/// `POST …/eventos/{p}/fechas`: agrega una fecha con sus recordatorios con [`GestionDeEventos::agregar_fecha`]; responde 201.
pub(crate) async fn agregar_fecha<G: GestionDeEventos, Q: ConsultasEventos>(
    State((comandos, consultas)): State<EstadoEventos<G, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<FechaDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let (empresa, producto) = (EmpresaId::desde(empresa), ProductoId::desde(producto));
    comandos
        .agregar_fecha(&actor, empresa, producto, d.a_nueva().map_err(regla)?)
        .await
        .map_err(a_http)?;
    let evento = evento_actual(consultas.as_ref(), &actor, empresa, producto).await?;
    Ok((StatusCode::CREATED, Json(evento)))
}

/// `PATCH …/eventos/{p}/fechas/{f}`: reemplaza los datos de la fecha y reprograma sus recordatorios no enviados con
/// [`GestionDeEventos::editar_fecha`].
pub(crate) async fn editar_fecha<G: GestionDeEventos, Q: ConsultasEventos>(
    State((comandos, consultas)): State<EstadoEventos<G, Q>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto, fecha)): RutaValida<(Uuid, Uuid, Uuid)>,
    JsonValido(d): JsonValido<FechaDto>,
) -> Result<Json<EventoRespuesta>, ErrorHttp> {
    let (empresa, producto) = (EmpresaId::desde(empresa), ProductoId::desde(producto));
    comandos
        .editar_fecha(
            &actor,
            empresa,
            FechaEventoId::desde(fecha),
            d.a_nueva().map_err(regla)?,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(
        evento_actual(consultas.as_ref(), &actor, empresa, producto).await?,
    ))
}

/// `POST …/inscripciones`: inscribe a un contacto con [`GestionDeInscripciones::inscribir`] (crea su pedido si no es gratis) y
/// responde 201.
pub(crate) async fn inscribir<I: GestionDeInscripciones>(
    State(comandos): State<Arc<I>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    JsonValido(d): JsonValido<InscribirDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let hecha = comandos
        .inscribir(&actor, EmpresaId::desde(empresa), d.a_datos().map_err(regla)?)
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(InscripcionCreada::from(hecha))))
}

/// `POST …/inscripciones/{i}/confirmacion`: confirma una inscripción registrada con [`GestionDeInscripciones::confirmar`].
pub(crate) async fn confirmar<I: GestionDeInscripciones>(
    State(comandos): State<Arc<I>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
) -> Result<StatusCode, ErrorHttp> {
    comandos
        .confirmar(&actor, EmpresaId::desde(empresa), InscripcionId::desde(id))
        .await
        .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST …/inscripciones/{i}/cancelacion`: cancela una inscripción y libera su cupo con [`GestionDeInscripciones::cancelar`].
pub(crate) async fn cancelar<I: GestionDeInscripciones>(
    State(comandos): State<Arc<I>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
) -> Result<StatusCode, ErrorHttp> {
    comandos
        .cancelar(&actor, EmpresaId::desde(empresa), InscripcionId::desde(id))
        .await
        .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST …/eventos/{p}/grupo`: anota en el grupo de WhatsApp a cada inscripción con
/// [`GestionDeInscripciones::marcar_en_grupo`]. Quien aún debe no entra y sale en `con_deuda`; otro error corta el pedido.
pub(crate) async fn agregar_al_grupo<I: GestionDeInscripciones>(
    State(comandos): State<Arc<I>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, _producto)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<GrupoDto>,
) -> Result<Json<ResultadoGrupo>, ErrorHttp> {
    if d.inscripciones.is_empty() || d.inscripciones.len() > MAX_GRUPO {
        return Err(ErrorHttp::dato_invalido(
            "inscripciones",
            format!("Envía de 1 a {MAX_GRUPO} inscripciones."),
        ));
    }
    let empresa = EmpresaId::desde(empresa);
    let mut resultado = ResultadoGrupo {
        agregadas: 0,
        con_deuda: vec![],
    };
    for id in d.inscripciones {
        match comandos
            .marcar_en_grupo(&actor, empresa, InscripcionId::desde(id))
            .await
        {
            Ok(()) => resultado.agregadas += 1,
            Err(ErrorDeEventos::Regla(ErrorEventos::ConDeuda)) => resultado.con_deuda.push(id),
            Err(e) => return Err(a_http(e)),
        }
    }
    Ok(Json(resultado))
}

/// El resultado de la puerta como respuesta.
fn checkin(h: &CheckinHecho) -> ResultadoCheckIn {
    ResultadoCheckIn {
        resultado: h.resultado.como_texto(),
        deuda_centimos: h.deuda_centavos,
        inscripcion: InscritoRespuesta::from(&h.inscripcion),
    }
}

/// `POST …/eventos/{p}/check-in`: lee una entrada en la puerta con [`GestionDePuerta::check_in`]; repetirla dice «ya ingresó».
pub(crate) async fn check_in<P: GestionDePuerta>(
    State(comandos): State<Arc<P>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, producto)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<CheckInDto>,
) -> Result<Json<ResultadoCheckIn>, ErrorHttp> {
    let hecho = comandos
        .check_in(
            &actor,
            EmpresaId::desde(empresa),
            ProductoId::desde(producto),
            &d.codigo,
        )
        .await
        .map_err(a_http)?;
    Ok(Json(checkin(&hecho)))
}

/// `POST …/inscripciones/{i}/llegada`: marca la llegada por id con [`GestionDePuerta::marcar_llegada`].
pub(crate) async fn marcar_llegada<P: GestionDePuerta>(
    State(comandos): State<Arc<P>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
) -> Result<Json<ResultadoCheckIn>, ErrorHttp> {
    let hecho = comandos
        .marcar_llegada(&actor, EmpresaId::desde(empresa), InscripcionId::desde(id))
        .await
        .map_err(a_http)?;
    Ok(Json(checkin(&hecho)))
}

/// `DELETE …/inscripciones/{i}/llegada`: deshace la llegada con [`GestionDePuerta::deshacer_llegada`].
pub(crate) async fn deshacer_llegada<P: GestionDePuerta>(
    State(comandos): State<Arc<P>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, id)): RutaValida<(Uuid, Uuid)>,
) -> Result<StatusCode, ErrorHttp> {
    comandos
        .deshacer_llegada(&actor, EmpresaId::desde(empresa), InscripcionId::desde(id))
        .await
        .map_err(a_http)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST …/eventos/{p}/lista-espera`: anota al contacto al final de la cola con [`GestionDeEspera::anotar`]; responde 201.
pub(crate) async fn anotar<E: GestionDeEspera>(
    State(comandos): State<Arc<E>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, _producto)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<AnotarDto>,
) -> Result<impl IntoResponse, ErrorHttp> {
    let id = comandos
        .anotar(
            &actor,
            EmpresaId::desde(empresa),
            FechaEventoId::desde(d.fecha_id),
            ContactoId::desde(d.contacto_id),
        )
        .await
        .map_err(a_http)?;
    Ok((StatusCode::CREATED, Json(Creado { id: id.valor() })))
}

/// `POST …/eventos/{p}/lista-espera/ofrecer`: ofrece el cupo a quien toca con [`GestionDeEspera::ofrecer_siguiente`].
pub(crate) async fn ofrecer<E: GestionDeEspera>(
    State(comandos): State<Arc<E>>,
    ActorActual(actor): ActorActual,
    RutaValida((empresa, _producto)): RutaValida<(Uuid, Uuid)>,
    JsonValido(d): JsonValido<OfrecerDto>,
) -> Result<Json<ResultadoOferta>, ErrorHttp> {
    let oferta = comandos
        .ofrecer_siguiente(
            &actor,
            EmpresaId::desde(empresa),
            FechaEventoId::desde(d.fecha_id),
        )
        .await
        .map_err(a_http)?;
    Ok(Json(oferta.into()))
}
