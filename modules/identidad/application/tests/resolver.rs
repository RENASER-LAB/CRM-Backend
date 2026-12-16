//! Pruebas de `ResolverActor` con dobles de los tres puertos. Cada regla con su camino que debe fallar.
// En los dobles de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

use identidad_application::ports::{ErrorIntrospeccion, Identidades, IntrospeccionTokens, PersonasDelCrm};
use identidad_application::{ErrorAcceso, ResolverActor, ResolverBot, ServicioIdentidad};
use identidad_domain::{DatosToken, ErrorSesion, ROL_ADMIN_PLATAFORMA, ROL_BOT};
use kernel::{CuentaBot, EmpresaId, ErrorAlmacen, Membresia, UsuarioId};
use std::collections::HashMap;
use std::sync::Mutex;
use uuid::Uuid;

const ROSA: UsuarioId = UsuarioId::desde(Uuid::from_u128(1));
const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const EMISOR: &str = "http://keycloak/realms/crm";

/// Keycloak de mentira: cada token tiene sus datos; `caido` simula que no responde.
#[derive(Default)]
struct Tokens {
    datos: HashMap<String, DatosToken>,
    caido: bool,
}

impl IntrospeccionTokens for Tokens {
    async fn introspectar(&self, token: &str) -> Result<DatosToken, ErrorIntrospeccion> {
        if self.caido {
            return Err(ErrorIntrospeccion("sin respuesta".into()));
        }
        Ok(self.datos.get(token).cloned().unwrap_or_default())
    }
}

#[derive(Default)]
struct Enlaces(Mutex<HashMap<(String, String), UsuarioId>>);

/// Mismo contrato que PostgreSQL: la cuenta enlazada se respeta y una persona tiene una sola cuenta.
impl Identidades for Enlaces {
    async fn persona_de(&self, emisor: &str, sujeto: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(&(emisor.into(), sujeto.into()))
            .copied())
    }

    async fn enlazar(
        &self,
        emisor: &str,
        sujeto: &str,
        persona: UsuarioId,
    ) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        let mut m = self.0.lock().unwrap();
        let clave = (emisor.to_string(), sujeto.to_string());
        if let Some(p) = m.get(&clave) {
            return Ok(Some(*p));
        }
        if m.values().any(|p| *p == persona) {
            return Ok(None);
        }
        m.insert(clave, persona);
        Ok(Some(persona))
    }
}

/// Rosa existe, con una membresía activa en la empresa A.
struct Personas;

impl PersonasDelCrm for Personas {
    async fn por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        Ok((correo == "rosa@renaser.pe").then_some(ROSA))
    }

    async fn membresias(&self, persona: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        Ok(if persona == ROSA {
            vec![Membresia {
                empresa: A,
                rol: "Gerencia".into(),
                permisos: vec![],
                activa: true,
            }]
        } else {
            vec![]
        })
    }
}

fn datos(sujeto: &str, correo: &str, verificado: bool, roles: &[&str]) -> DatosToken {
    DatosToken {
        activo: true,
        emisor: Some(EMISOR.into()),
        sujeto: Some(sujeto.into()),
        correo: Some(correo.into()),
        correo_verificado: verificado,
        roles: roles.iter().map(|r| r.to_string()).collect(),
        cliente: Some(format!("cliente-{sujeto}")),
    }
}

fn servicio(tokens: &[(&str, DatosToken)]) -> ServicioIdentidad<Tokens, Enlaces, Personas> {
    let t = Tokens {
        datos: tokens.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
        caido: false,
    };
    ServicioIdentidad::nuevo(t, Enlaces::default(), Personas)
}

// Aceptación: 003-H4-E1
#[tokio::test]
async fn la_primera_vez_se_enlaza_por_correo_verificado_y_trae_sus_membresias() {
    let s = servicio(&[("t1", datos("kc-rosa", "Rosa@Renaser.pe", true, &[]))]);
    let actor = s.resolver("t1").await.unwrap();
    assert_eq!(actor.usuario, Some(ROSA));
    assert!(!actor.admin_plataforma);
    assert_eq!(actor.membresias.len(), 1);
}

// Aceptación: 003-H4-E1
#[tokio::test]
async fn despues_se_reconoce_por_la_cuenta_aunque_cambie_el_correo() {
    let s = servicio(&[
        ("t1", datos("kc-rosa", "rosa@renaser.pe", true, &[])),
        ("t2", datos("kc-rosa", "otro@correo.pe", false, &[])),
    ]);
    s.resolver("t1").await.unwrap();
    assert_eq!(s.resolver("t2").await.unwrap().usuario, Some(ROSA));
}

// Aceptación: 003-H4-E2
// Seguridad: un correo sin verificar no se enlaza: nadie entra con el correo de otra persona.
#[tokio::test]
async fn con_correo_sin_verificar_no_se_enlaza_y_no_ve_ninguna_empresa() {
    let s = servicio(&[("t1", datos("kc-falso", "rosa@renaser.pe", false, &[]))]);
    let actor = s.resolver("t1").await.unwrap();
    assert_eq!(actor.usuario, None);
    assert!(actor.membresias.is_empty());
}

// Seguridad: un correo desconocido no crea personas ni da acceso.
#[tokio::test]
async fn un_correo_que_no_es_de_nadie_no_crea_personas() {
    let s = servicio(&[("t1", datos("kc-juan", "juan@renaser.pe", true, &[]))]);
    assert_eq!(s.resolver("t1").await.unwrap().usuario, None);
}

// Seguridad: el rol de plataforma solo sale del rol de Keycloak.
#[tokio::test]
async fn admin_plataforma_sale_del_rol_de_keycloak_aunque_no_sea_persona_del_crm() {
    let s = servicio(&[(
        "t1",
        datos("kc-ricardo", "ricardo@renaser.pe", true, &[ROL_ADMIN_PLATAFORMA]),
    )]);
    let actor = s.resolver("t1").await.unwrap();
    assert!(actor.admin_plataforma);
    assert_eq!(actor.usuario, None);
}

// Aceptación: 003-H1-E2
// Seguridad: un token desconocido o revocado no autentica.
#[tokio::test]
async fn un_token_desconocido_o_revocado_no_autentica() {
    let s = servicio(&[]);
    assert_eq!(
        s.resolver("vencido").await,
        Err(ErrorAcceso::NoAutenticado(ErrorSesion::Inactivo))
    );
}

// Seguridad: si Keycloak no responde, nada pasa.
#[tokio::test]
async fn si_keycloak_no_responde_no_se_deja_pasar() {
    let t = Tokens {
        datos: HashMap::new(),
        caido: true,
    };
    let s = ServicioIdentidad::nuevo(t, Enlaces::default(), Personas);
    assert!(matches!(
        s.resolver("t1").await,
        Err(ErrorAcceso::ProveedorNoDisponible(_))
    ));
}

// Seguridad: una persona tiene una sola cuenta de Keycloak; otra con su correo no entra.
#[tokio::test]
async fn una_persona_tiene_una_sola_cuenta_y_otra_cuenta_con_su_correo_no_entra() {
    let s = servicio(&[
        ("t1", datos("kc-rosa", "rosa@renaser.pe", true, &[])),
        ("t2", datos("kc-otra-cuenta", "rosa@renaser.pe", true, &[])),
    ]);
    assert_eq!(s.resolver("t1").await.unwrap().usuario, Some(ROSA));
    assert_eq!(
        s.resolver("t2").await,
        Err(ErrorAcceso::NoAutenticado(ErrorSesion::PersonaDeOtraCuenta))
    );
}

// Seguridad: un token enorme se rechaza sin molestar a Keycloak.
#[tokio::test]
async fn un_token_enorme_se_rechaza_sin_preguntar_a_keycloak() {
    let t = Tokens {
        datos: HashMap::new(),
        caido: true,
    };
    let s = ServicioIdentidad::nuevo(t, Enlaces::default(), Personas);
    let enorme = "a".repeat(identidad_domain::TOPE_TOKEN + 1);
    assert_eq!(
        s.resolver(&enorme).await,
        Err(ErrorAcceso::NoAutenticado(ErrorSesion::TokenFueraDeTamano))
    );
}

#[tokio::test]
async fn la_cuenta_del_bot_valida_como_bot_y_no_como_persona() {
    // Aceptación: 017-A25
    let s = servicio(&[
        ("bot", datos("kc-bot", "", false, &[ROL_BOT])),
        ("rosa", datos("kc-rosa", "rosa@renaser.pe", true, &[])),
        (
            "admin",
            datos("kc-admin", "admin@x.pe", true, &[ROL_ADMIN_PLATAFORMA]),
        ),
    ]);
    assert_eq!(
        s.validar_bot("bot").await,
        Ok(CuentaBot {
            cliente: "cliente-kc-bot".into()
        })
    );
    // Una persona (con o sin admin-plataforma) no es el bot.
    assert_eq!(s.validar_bot("rosa").await, Err(ErrorAcceso::NoEsBot));
    assert_eq!(s.validar_bot("admin").await, Err(ErrorAcceso::NoEsBot));
    // La cuenta del bot nunca actúa como persona, aunque el token sea válido.
    assert_eq!(s.resolver("bot").await, Err(ErrorAcceso::CuentaDeServicio));
}

#[tokio::test]
async fn una_cuenta_con_el_rol_bot_pero_sin_cliente_no_es_una_cuenta_de_numero() {
    // Aceptación: 017-A38
    let sin_cliente = DatosToken {
        cliente: None,
        ..datos("kc-bot", "", false, &[ROL_BOT])
    };
    let s = servicio(&[("bot", sin_cliente)]);
    assert_eq!(s.validar_bot("bot").await, Err(ErrorAcceso::NoEsBot));
}

#[tokio::test]
async fn validar_al_bot_rechaza_tokens_vencidos_enormes_o_con_el_proveedor_caido() {
    // Aceptación: 017-A25
    let s = servicio(&[("bot", datos("kc-bot", "", false, &[ROL_BOT]))]);
    assert_eq!(
        s.validar_bot("vencido").await,
        Err(ErrorAcceso::NoAutenticado(ErrorSesion::Inactivo))
    );
    assert_eq!(
        s.validar_bot(&"a".repeat(5000)).await,
        Err(ErrorAcceso::NoAutenticado(ErrorSesion::TokenFueraDeTamano))
    );
    let caido = ServicioIdentidad::nuevo(
        Tokens {
            caido: true,
            ..Tokens::default()
        },
        Enlaces::default(),
        Personas,
    );
    assert!(matches!(
        caido.validar_bot("bot").await,
        Err(ErrorAcceso::ProveedorNoDisponible(_))
    ));
}

// Aceptación: 013-R7
// Seguridad: aceptar una invitación compara contra el correo VERIFICADO de la sesión: uno sin verificar no llega como correo.
#[tokio::test]
async fn la_sesion_trae_su_correo_solo_si_esta_verificado_y_en_minusculas() {
    let s = servicio(&[
        ("t1", datos("kc-rosa", " Rosa@Renaser.pe ", true, &[])),
        ("t2", datos("kc-otra", "otra@renaser.pe", false, &[])),
    ]);
    let (actor, correo) = s.resolver_con_correo("t1").await.unwrap();
    assert_eq!(actor.usuario, Some(ROSA));
    assert_eq!(correo.as_deref(), Some("rosa@renaser.pe"));
    let (_, sin_verificar) = s.resolver_con_correo("t2").await.unwrap();
    assert_eq!(sin_verificar, None);
    assert!(s.resolver_con_correo("no-existe").await.is_err());
}
