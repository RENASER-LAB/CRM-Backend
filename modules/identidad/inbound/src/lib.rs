//! Adaptador de entrada de identidad: el middleware de Axum que exige sesión en `/v1`. Lee el token, lo resuelve con
//! [`ResolverActor`] y deja el [`kernel::Actor`] en el pedido, donde lo toma `plataforma::http::ActorActual`.

use axum::Json;
use axum::Router;
use axum::extract::{Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use identidad_application::{ErrorAcceso, ResolverActor, ResolverBot};
use plataforma::http::{ActorActual, CorreoVerificadoActual, ErrorHttp};
use serde::Serialize;
use std::sync::Arc;
use uuid::Uuid;

/// Respuesta de `GET /v1/yo` (ARCH-03: separada de `kernel::Actor`). El frontend la usa para saber a qué espacio
/// mandar a la persona; su nombre y correo los tiene en el token de Keycloak.
#[derive(Serialize)]
struct YoDto {
    /// `null` si la cuenta no está enlazada a ninguna persona del CRM (por ejemplo, un admin-plataforma).
    usuario_id: Option<Uuid>,
    admin_plataforma: bool,
    membresias: Vec<MembresiaDto>,
}

/// Una membresía en `GET /v1/yo`. `activa` es el estado de la membresía, no el de la empresa.
#[derive(Serialize)]
struct MembresiaDto {
    empresa_id: Uuid,
    rol: String,
    activa: bool,
}

/// `GET /v1/yo`: quién hizo el pedido, con sus empresas y su rol en cada una. Sale del actor que dejó
/// [`exigir_sesion`]: no consulta la base. Las membresías van ordenadas por empresa, para que el orden sea estable.
async fn yo(ActorActual(actor): ActorActual) -> Json<YoDto> {
    let mut membresias = actor.membresias;
    membresias.sort_by_key(|m| m.empresa);
    Json(YoDto {
        usuario_id: actor.usuario.map(kernel::UsuarioId::valor),
        admin_plataforma: actor.admin_plataforma,
        membresias: membresias
            .into_iter()
            .map(|m| MembresiaDto {
                empresa_id: m.empresa.valor(),
                rol: m.rol,
                activa: m.activa,
            })
            .collect(),
    })
}

/// Rutas propias de identidad. `apps/api` las monta junto a las demás de `/v1`, detrás de [`exigir_sesion`].
pub fn rutas() -> Router {
    Router::new().route("/v1/yo", get(yo))
}

/// Saca el token de `Authorization: Bearer <token>`. El esquema no distingue mayúsculas (RFC 6750 y RFC 9110).
fn token_portador(req: &Request) -> Option<&str> {
    let valor = req.headers().get(AUTHORIZATION)?.to_str().ok()?;
    let (esquema, token) = valor.split_once(' ')?;
    let token = token.trim();
    (esquema.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

/// Traduce el error de acceso a HTTP: sesión inválida 401; Keycloak caído 503 (nunca deja pasar, FR-008). La traza
/// lleva el motivo y el id del pedido (lo pone el span de plataforma), nunca el token (FR-009).
fn a_http(e: ErrorAcceso) -> ErrorHttp {
    match e {
        ErrorAcceso::NoAutenticado(motivo) => {
            tracing::info!(%motivo, "sesión rechazada");
            ErrorHttp::no_autenticado()
        }
        ErrorAcceso::ProveedorNoDisponible(detalle) => {
            tracing::warn!(%detalle, "no se pudo validar la sesión");
            ErrorHttp::no_disponible()
        }
        ErrorAcceso::Almacen(e) => e.into(),
        // La cuenta es válida pero no es para esto: 403, y queda en las trazas sin token.
        ErrorAcceso::CuentaDeServicio => {
            tracing::info!(
                motivo = "cuenta de servicio en una ruta de personas",
                "cuenta rechazada para esta ruta"
            );
            ErrorHttp::sin_permiso()
        }
        ErrorAcceso::NoEsBot => {
            tracing::info!(
                motivo = "cuenta que no es la del bot en una ruta del bot",
                "cuenta rechazada para esta ruta"
            );
            ErrorHttp::sin_permiso()
        }
    }
}

/// Middleware para `axum::middleware::from_fn_with_state`: sin token responde 401; con token, resuelve el actor con
/// [`ResolverActor::resolver`] y sigue con el pedido.
pub async fn exigir_sesion<R: ResolverActor + 'static>(
    State(resolver): State<Arc<R>>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(token) = token_portador(&req) else {
        tracing::info!(motivo = "sin token", "sesión rechazada");
        return ErrorHttp::no_autenticado().into_response();
    };
    match resolver.resolver_con_correo(token).await {
        Ok((actor, correo)) => {
            req.extensions_mut().insert(actor);
            req.extensions_mut().insert(CorreoVerificadoActual(correo));
            next.run(req).await
        }
        Err(e) => a_http(e).into_response(),
    }
}

/// Middleware para `axum::middleware::from_fn_with_state` de las rutas del bot (`/v1/bot`): sin token responde 401; con el
/// token de una cuenta que no es la del bot (una persona), 403; con la cuenta del bot, sigue con el pedido. Hermano de
/// [`exigir_sesion`]: no deja un actor en el pedido (el bot no es una persona) sino su [`kernel::CuentaBot`], de la que sale
/// el número con el que trabaja.
pub async fn exigir_bot<R: ResolverBot + 'static>(
    State(resolver): State<Arc<R>>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(token) = token_portador(&req) else {
        tracing::info!(motivo = "sin token", "sesión rechazada");
        return ErrorHttp::no_autenticado().into_response();
    };
    match resolver.validar_bot(token).await {
        Ok(cuenta) => {
            req.extensions_mut().insert(cuenta);
            next.run(req).await
        }
        Err(e) => a_http(e).into_response(),
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::http::StatusCode;
    use axum::routing::get;
    use identidad_application::ports::ErrorIntrospeccion;
    use identidad_domain::ErrorSesion;
    use kernel::{Actor, CuentaBot};
    use plataforma::http::ActorActual;
    use tower::ServiceExt;

    /// Resuelve según el token: «bueno» da un actor admin, «caido» simula Keycloak caído, lo demás es inválido.
    struct Falso;

    impl ResolverActor for Falso {
        async fn resolver(&self, token: &str) -> Result<Actor, ErrorAcceso> {
            match token {
                "bueno" => Ok(Actor {
                    usuario: None,
                    admin_plataforma: true,
                    membresias: vec![],
                }),
                "caido" => Err(ErrorIntrospeccion("sin respuesta".into()).into()),
                _ => Err(ErrorSesion::Inactivo.into()),
            }
        }
    }

    /// Con la implementación por defecto, el middleware deja un correo vacío: nunca uno inventado.
    #[tokio::test]
    async fn el_middleware_deja_el_correo_verificado_de_la_sesion() {
        use plataforma::http::CorreoVerificadoActual;
        let app = Router::new()
            .route(
                "/",
                get(|CorreoVerificadoActual(c): CorreoVerificadoActual| async move { format!("{c:?}") }),
            )
            .route_layer(axum::middleware::from_fn_with_state(
                Arc::new(Falso),
                exigir_sesion::<Falso>,
            ));
        let req = Request::builder()
            .uri("/")
            .header(AUTHORIZATION, "Bearer bueno")
            .body(Body::empty())
            .unwrap();
        let r = app.oneshot(req).await.unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let cuerpo = axum::body::to_bytes(r.into_body(), 1024).await.unwrap();
        assert_eq!(&cuerpo[..], b"None");
    }

    async fn pedir(autorizacion: Option<&str>) -> StatusCode {
        let app = Router::new()
            .route(
                "/",
                get(|ActorActual(a): ActorActual| async move { a.admin_plataforma.to_string() }),
            )
            .route_layer(axum::middleware::from_fn_with_state(
                Arc::new(Falso),
                exigir_sesion::<Falso>,
            ));
        let mut req = Request::builder().uri("/");
        if let Some(v) = autorizacion {
            req = req.header(AUTHORIZATION, v);
        }
        app.oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn con_token_valido_pasa_con_su_actor() {
        assert_eq!(pedir(Some("Bearer bueno")).await, StatusCode::OK);
        assert_eq!(pedir(Some("bearer bueno")).await, StatusCode::OK);
    }

    // Aceptación: 003-H1-E1
    // Seguridad: sin token o con otro esquema de autorización, 401.
    #[tokio::test]
    async fn sin_token_o_con_otro_esquema_es_401() {
        assert_eq!(pedir(None).await, StatusCode::UNAUTHORIZED);
        assert_eq!(pedir(Some("Basic bueno")).await, StatusCode::UNAUTHORIZED);
        assert_eq!(pedir(Some("Bearer ")).await, StatusCode::UNAUTHORIZED);
    }

    /// Resuelve según el token: «bot» es la cuenta del bot, «caido» simula Keycloak caído y lo demás, una persona o nada.
    struct FalsoBot;

    impl ResolverBot for FalsoBot {
        async fn validar_bot(&self, token: &str) -> Result<CuentaBot, ErrorAcceso> {
            match token {
                "bot" => Ok(CuentaBot {
                    cliente: "bot-prueba".into(),
                }),
                "persona" => Err(ErrorAcceso::NoEsBot),
                "caido" => Err(ErrorIntrospeccion("sin respuesta".into()).into()),
                _ => Err(ErrorSesion::Inactivo.into()),
            }
        }
    }

    async fn pedir_al_bot(autorizacion: Option<&str>) -> StatusCode {
        let app = Router::new().route("/", get(|| async { "ok" })).route_layer(
            axum::middleware::from_fn_with_state(Arc::new(FalsoBot), exigir_bot::<FalsoBot>),
        );
        let mut req = Request::builder().uri("/");
        if let Some(v) = autorizacion {
            req = req.header(AUTHORIZATION, v);
        }
        app.oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn la_ruta_del_bot_solo_deja_pasar_a_la_cuenta_del_bot() {
        assert_eq!(pedir_al_bot(Some("Bearer bot")).await, StatusCode::OK);
        assert_eq!(pedir_al_bot(Some("Bearer persona")).await, StatusCode::FORBIDDEN);
        assert_eq!(pedir_al_bot(None).await, StatusCode::UNAUTHORIZED);
        assert_eq!(
            pedir_al_bot(Some("Bearer vencido")).await,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            pedir_al_bot(Some("Bearer caido")).await,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn una_cuenta_de_servicio_en_una_ruta_de_personas_es_403() {
        struct ConBot;
        impl ResolverActor for ConBot {
            async fn resolver(&self, _: &str) -> Result<Actor, ErrorAcceso> {
                Err(ErrorAcceso::CuentaDeServicio)
            }
        }
        let app = Router::new().route("/", get(|| async { "ok" })).route_layer(
            axum::middleware::from_fn_with_state(Arc::new(ConBot), exigir_sesion::<ConBot>),
        );
        let req = Request::builder()
            .uri("/")
            .header(AUTHORIZATION, "Bearer x")
            .body(Body::empty())
            .unwrap();
        assert_eq!(app.oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
    }

    // Seguridad: un token inválido es 401 y Keycloak caído es 503, nunca un acceso.
    #[tokio::test]
    async fn token_invalido_es_401_y_keycloak_caido_es_503() {
        assert_eq!(pedir(Some("Bearer vencido")).await, StatusCode::UNAUTHORIZED);
        assert_eq!(pedir(Some("Bearer caido")).await, StatusCode::SERVICE_UNAVAILABLE);
    }
}
