//! Casos de uso de las invitaciones con dobles en memoria de los puertos (spec 013, pieza B). Prueban el orden (permiso,
//! datos, guardar, mandar), que nada pasa sin permiso, y que aceptar da SIEMPRE el mismo error sin revelar por qué.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kernel::{
    Actor, Autor, EmpresaId, ErrorAlmacen, Membresia, Permiso, ROL_ADMINISTRADOR, RolId, UsuarioId, Version,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use time::{Duration, OffsetDateTime};
use usuarios_application::ports::outbound::{
    AltaInvitacion, BuscarInvitacion, ConsultaEmpresa, CuentasDeAcceso, DatosDelCorreo, EnviarInvitacion,
    ErrorCorreoInvitacion, ErrorCuentas, ErrorGuardarInvitacion, EstadoEmpresa, GeneradorDeTokens,
    GuardarInvitacion, InvitacionGuardada, LeerInvitaciones, Reenvio, Reloj,
};
use usuarios_application::{
    ComandosInvitaciones, ConsultasInvitaciones, ErrorInvitaciones, InvitacionVista, InvitarPersona,
    ServicioComandosInvitaciones, ServicioConsultasInvitaciones,
};
use usuarios_domain::{
    AccesoInvitado, Correo, ESPERA_ENTRE_ENVIOS, EstadoInvitacion, EstadoMembresia, Invitacion, InvitacionId,
    MAX_ENVIOS_POR_INVITACION, MAX_INVITACIONES_POR_VENTANA, Miembro, NombrePersona, Rol, TopeDeCorreo,
    VENTANA_DE_INVITACIONES, VIGENCIA_INVITACION, es_rol_administrador,
};
use uuid::Uuid;

/// 2026-12-16 10:00 UTC.
fn t0() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_797_415_200).unwrap()
}

struct Registro {
    invitacion: Invitacion,
    token: String,
    rol_nombre: String,
    rol_es_sistema: bool,
    /// La hora del último envío, que alimenta los topes de correo como `ultimo_envio_en` en PostgreSQL.
    ultimo_envio: OffsetDateTime,
}

/// Un mundo en memoria que cumple todos los puertos con el contrato de PostgreSQL: una pendiente por correo y empresa, un
/// token que cambia al reenviar, aceptar que exige seguir pendiente y vigente, y cada empresa ve solo lo suyo.
#[derive(Clone, Default)]
struct Mundo {
    invitaciones: Arc<Mutex<Vec<Registro>>>,
    anotadas: Arc<Mutex<Vec<(&'static str, Uuid)>>>,
    cuentas: Arc<Mutex<Vec<String>>>,
    correos: Arc<Mutex<Vec<(String, String, i32)>>>,
    miembros: Arc<Mutex<Vec<(EmpresaId, String)>>>,
    empresas: Arc<Mutex<HashMap<EmpresaId, EstadoEmpresa>>>,
    ahora: Arc<Mutex<Option<OffsetDateTime>>>,
    falla_cuentas: Arc<Mutex<Option<ErrorCuentas>>>,
    falla_correo: Arc<Mutex<bool>>,
    /// Los roles que no son «Marketing» (el de siempre): el nombre y si es del sistema, por id.
    roles: Arc<Mutex<HashMap<RolId, (String, bool)>>>,
    contador: Arc<Mutex<u128>>,
}

impl Mundo {
    fn con_empresa(self, e: EmpresaId, estado: EstadoEmpresa) -> Self {
        self.empresas.lock().unwrap().insert(e, estado);
        self
    }
    /// Declara un rol de la empresa con ese nombre, del sistema o no.
    fn con_rol(self, id: RolId, nombre: &str, es_sistema: bool) -> Self {
        self.roles
            .lock()
            .unwrap()
            .insert(id, (nombre.to_owned(), es_sistema));
        self
    }
    /// El nombre y el tipo del rol, como los leería PostgreSQL con el `JOIN` de la sentencia que escribe.
    fn rol(&self, id: RolId) -> (String, bool) {
        self.roles
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .unwrap_or_else(|| ("Marketing".into(), true))
    }
    fn avanzar(&self, d: Duration) {
        let mut a = self.ahora.lock().unwrap();
        *a = Some(a.unwrap_or_else(t0) + d);
    }
    fn id(&self) -> Uuid {
        let mut c = self.contador.lock().unwrap();
        *c += 1;
        Uuid::from_u128(*c)
    }
    fn anotadas(&self) -> Vec<&'static str> {
        self.anotadas.lock().unwrap().iter().map(|(a, _)| *a).collect()
    }
    /// El token vigente de la única invitación guardada.
    fn token(&self) -> String {
        self.invitaciones.lock().unwrap()[0].token.clone()
    }
    fn tomar(&self, empresa: EmpresaId, id: InvitacionId) -> Result<usize, ErrorGuardarInvitacion> {
        self.invitaciones
            .lock()
            .unwrap()
            .iter()
            .position(|r| r.invitacion.empresa == empresa && r.invitacion.id == id)
            .ok_or(ErrorGuardarInvitacion::NoExiste)
    }
}

impl ConsultaEmpresa for Mundo {
    async fn estado(&self, e: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.empresas.lock().unwrap().get(&e).copied())
    }
}
impl Reloj for Mundo {
    fn ahora(&self) -> OffsetDateTime {
        self.ahora.lock().unwrap().unwrap_or_else(t0)
    }
}
impl GeneradorDeTokens for Mundo {
    fn nuevo(&self) -> String {
        format!("token-{}", self.id())
    }
}
impl CuentasDeAcceso for Mundo {
    async fn preparar_cuenta(&self, correo: &str, _n: &str, vigencia: Duration) -> Result<(), ErrorCuentas> {
        assert_eq!(vigencia, VIGENCIA_INVITACION);
        if let Some(e) = self.falla_cuentas.lock().unwrap().clone() {
            return Err(e);
        }
        self.cuentas.lock().unwrap().push(correo.to_owned());
        Ok(())
    }
}
impl EnviarInvitacion for Mundo {
    async fn enviar(&self, d: &DatosDelCorreo<'_>) -> Result<(), ErrorCorreoInvitacion> {
        if *self.falla_correo.lock().unwrap() {
            return Err(ErrorCorreoInvitacion);
        }
        self.correos
            .lock()
            .unwrap()
            .push((d.correo.to_owned(), d.token.to_owned(), d.envios));
        Ok(())
    }
}
impl BuscarInvitacion for Mundo {
    async fn por_token(&self, token: &str) -> Result<Option<Invitacion>, ErrorAlmacen> {
        Ok(self
            .invitaciones
            .lock()
            .unwrap()
            .iter()
            .find(|r| r.token == token)
            .map(|r| r.invitacion.clone()))
    }
}
impl GuardarInvitacion for Mundo {
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alta: &AltaInvitacion<'_>,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let _ = autor;
        let correo = alta.nueva.correo.como_texto();
        if self
            .miembros
            .lock()
            .unwrap()
            .iter()
            .any(|(e, c)| *e == empresa && c == correo)
        {
            return Err(ErrorGuardarInvitacion::YaEsMiembro);
        }
        let mut v = self.invitaciones.lock().unwrap();
        if v.iter().any(|r| {
            r.invitacion.empresa == empresa
                && r.invitacion.correo == alta.nueva.correo
                && r.invitacion.estado == EstadoInvitacion::Pendiente
        }) {
            return Err(ErrorGuardarInvitacion::YaHayPendiente);
        }
        // Los topes de correo y la regla del Administrador, como PostgreSQL en la misma transacción (LSP).
        let ventana = alta.ahora - VENTANA_DE_INVITACIONES;
        let creadas = v
            .iter()
            .filter(|r| r.invitacion.empresa == empresa && r.invitacion.creado_en > ventana)
            .count();
        Invitacion::comprobar_alta(i64::try_from(creadas).unwrap())?;
        let (rol_nombre, rol_es_sistema) = self.rol(alta.rol);
        if !alta
            .facultad
            .puede_cambiar_rol(None, es_rol_administrador(&rol_nombre, rol_es_sistema))
        {
            return Err(ErrorGuardarInvitacion::SoloAdministrador);
        }
        let invitacion = Invitacion {
            id: InvitacionId::desde(self.id()),
            empresa,
            correo: alta.nueva.correo.clone(),
            nombre: alta.nueva.nombre.clone(),
            rol: alta.rol,
            acceso: alta.nueva.acceso,
            estado: EstadoInvitacion::Pendiente,
            invitado_por: alta.invitado_por,
            envios: 1,
            expira_en: alta.expira_en,
            creado_en: alta.ahora,
        };
        self.anotadas
            .lock()
            .unwrap()
            .push(("invitar", invitacion.id.valor()));
        v.push(Registro {
            invitacion: invitacion.clone(),
            token: alta.token.to_owned(),
            rol_nombre: rol_nombre.clone(),
            rol_es_sistema,
            ultimo_envio: alta.ahora,
        });
        Ok(InvitacionGuardada {
            invitacion,
            rol_nombre,
            rol_es_sistema,
        })
    }
    async fn reenviar(
        &self,
        _autor: &Autor,
        empresa: EmpresaId,
        id: InvitacionId,
        r: &Reenvio<'_>,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let (token, expira_en, ahora) = (r.token, r.expira_en, r.ahora);
        let i = self.tomar(empresa, id)?;
        let mut v = self.invitaciones.lock().unwrap();
        if !v[i].invitacion.se_puede_cambiar() {
            return Err(ErrorGuardarInvitacion::NoPendiente);
        }
        Invitacion::comprobar_reenvio(v[i].invitacion.envios, v[i].ultimo_envio, ahora)?;
        // Como el adaptador: la regla del Administrador con el rol de la invitación.
        let es_admin = usuarios_domain::es_rol_administrador(&v[i].rol_nombre, v[i].rol_es_sistema);
        if !r.facultad.puede_cambiar_rol(None, es_admin) {
            return Err(ErrorGuardarInvitacion::SoloAdministrador);
        }
        v[i].token = token.to_owned();
        v[i].invitacion.envios += 1;
        v[i].invitacion.expira_en = expira_en;
        v[i].ultimo_envio = ahora;
        self.anotadas.lock().unwrap().push(("reenviar", id.valor()));
        Ok(InvitacionGuardada {
            invitacion: v[i].invitacion.clone(),
            rol_nombre: v[i].rol_nombre.clone(),
            rol_es_sistema: v[i].rol_es_sistema,
        })
    }
    async fn anular(
        &self,
        _autor: &Autor,
        empresa: EmpresaId,
        id: InvitacionId,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let i = self.tomar(empresa, id)?;
        let mut v = self.invitaciones.lock().unwrap();
        if !v[i].invitacion.se_puede_cambiar() {
            return Err(ErrorGuardarInvitacion::NoPendiente);
        }
        v[i].invitacion.estado = EstadoInvitacion::Anulada;
        self.anotadas.lock().unwrap().push(("anular", id.valor()));
        Ok(InvitacionGuardada {
            invitacion: v[i].invitacion.clone(),
            rol_nombre: v[i].rol_nombre.clone(),
            rol_es_sistema: v[i].rol_es_sistema,
        })
    }
    async fn aceptar(
        &self,
        invitacion: &Invitacion,
        token: &str,
        ahora: OffsetDateTime,
    ) -> Result<Miembro, ErrorGuardarInvitacion> {
        let i = self.tomar(invitacion.empresa, invitacion.id)?;
        let mut v = self.invitaciones.lock().unwrap();
        // Como el UPDATE condicionado de PostgreSQL: solo si sigue pendiente, vigente y con ese mismo token.
        if !v[i].invitacion.se_puede_cambiar() || v[i].invitacion.vencida_en(ahora) || v[i].token != token {
            return Err(ErrorGuardarInvitacion::NoPendiente);
        }
        v[i].invitacion.estado = EstadoInvitacion::Aceptada;
        self.miembros
            .lock()
            .unwrap()
            .push((invitacion.empresa, invitacion.correo.como_texto().to_owned()));
        self.anotadas
            .lock()
            .unwrap()
            .push(("aceptar", invitacion.id.valor()));
        Ok(Miembro {
            usuario_id: UsuarioId::desde(Uuid::from_u128(900)),
            correo: invitacion.correo.clone(),
            nombre: invitacion.nombre.clone(),
            rol: Rol {
                id: invitacion.rol,
                nombre: "Marketing".into(),
                es_sistema: true,
            },
            estado: EstadoMembresia::Activa,
            version: Version(1),
            creado_en: ahora,
        })
    }
}
impl LeerInvitaciones for Mundo {
    async fn pendientes(&self, empresa: EmpresaId) -> Result<Vec<InvitacionVista>, ErrorAlmacen> {
        let ahora = self.ahora();
        Ok(self
            .invitaciones
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.invitacion.empresa == empresa && r.invitacion.estado == EstadoInvitacion::Pendiente)
            .map(|r| InvitacionVista {
                id: r.invitacion.id,
                correo: r.invitacion.correo.como_texto().into(),
                nombre: r.invitacion.nombre.como_texto().into(),
                rol: usuarios_application::RolVista {
                    id: r.invitacion.rol,
                    nombre: r.rol_nombre.clone(),
                    es_sistema: r.rol_es_sistema,
                },
                acceso: r.invitacion.acceso.como_texto(),
                estado: r.invitacion.estado_en(ahora).como_texto(),
                envios: r.invitacion.envios,
                invitado_por: r.invitacion.invitado_por,
                expira_en: r.invitacion.expira_en,
                creado_en: r.invitacion.creado_en,
            })
            .collect())
    }
}

const E1: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xE1));
const E2: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xE2));

type Comandos = ServicioComandosInvitaciones<Mundo, Mundo, Mundo, Mundo, Mundo, Mundo, Mundo>;

fn comandos(m: &Mundo) -> Comandos {
    ServicioComandosInvitaciones::nuevo(
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
    )
}

fn mundo() -> Mundo {
    Mundo::default()
        .con_empresa(E1, EstadoEmpresa::Activa)
        .con_empresa(E2, EstadoEmpresa::Activa)
}

/// Un miembro activo de la empresa con esos permisos.
fn miembro(empresa: EmpresaId, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(7))),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: "Rol".into(),
            permisos: permisos.to_vec(),
            marcas: None,
            activa: true,
        }],
    }
}

fn administrador() -> Actor {
    miembro(E1, &[Permiso::InvitacionesManejar])
}

fn datos(correo: &str, acceso: &str) -> InvitarPersona {
    InvitarPersona {
        correo: correo.into(),
        nombre: "Rosa Quispe".into(),
        rol_id: RolId::desde(Uuid::from_u128(50)),
        acceso: acceso.into(),
    }
}

// Aceptación: 013-R5
#[tokio::test]
async fn invitar_guarda_prepara_la_cuenta_y_manda_el_correo_con_el_token() {
    let m = mundo();
    let v = comandos(&m)
        .invitar(&administrador(), E1, datos("Rosa@Renaser.pe", "contrasena"))
        .await
        .unwrap();
    assert_eq!(v.correo, "rosa@renaser.pe");
    assert_eq!(v.estado, "pendiente");
    assert_eq!(v.acceso, "contrasena");
    assert_eq!(v.envios, 1);
    assert_eq!(v.expira_en, t0() + VIGENCIA_INVITACION);
    assert_eq!(m.anotadas(), vec!["invitar"]);
    assert_eq!(*m.cuentas.lock().unwrap(), vec!["rosa@renaser.pe"]);
    assert_eq!(
        *m.correos.lock().unwrap(),
        vec![("rosa@renaser.pe".into(), m.token(), 1)]
    );
}

// Aceptación: 013-R8
#[tokio::test]
async fn quien_entra_con_google_no_recibe_cuenta_de_keycloak_pero_si_el_correo() {
    let m = mundo();
    comandos(&m)
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    assert!(m.cuentas.lock().unwrap().is_empty());
    assert_eq!(m.correos.lock().unwrap().len(), 1);
}

// Seguridad: sin `invitaciones:manejar` no se guarda ni se manda nada (403); una empresa ajena es 404; una suspendida no admite.
#[tokio::test]
async fn sin_el_permiso_no_pasa_nada() {
    let m = mundo();
    let c = comandos(&m);
    let sin_permiso = miembro(E1, &[Permiso::PersonasManejar, Permiso::PersonasVer]);
    let r = c
        .invitar(&sin_permiso, E1, datos("rosa@renaser.pe", "contrasena"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::SinPermiso);
    // El camino que falla también para los datos malos: a quien no tiene permiso no se le habla de ellos.
    let r = c
        .invitar(&sin_permiso, E1, datos("no-es-correo", "contrasena"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::SinPermiso);
    let ajeno = miembro(E2, &[Permiso::InvitacionesManejar]);
    let r = c
        .invitar(&ajeno, E1, datos("rosa@renaser.pe", "contrasena"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::EmpresaNoExiste);
    let r = c
        .invitar(
            &administrador(),
            EmpresaId::desde(Uuid::from_u128(0xFF)),
            datos("a@b.pe", "google"),
        )
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::EmpresaNoExiste);
    assert!(m.invitaciones.lock().unwrap().is_empty());
    assert!(m.cuentas.lock().unwrap().is_empty());
    assert!(m.correos.lock().unwrap().is_empty());
    let suspendida = mundo().con_empresa(E1, EstadoEmpresa::Suspendida);
    // Un miembro ya no ve una empresa suspendida (404); admin-plataforma la ve y recibe el motivo.
    let r = comandos(&suspendida)
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::EmpresaNoExiste);
    let plataforma = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    let r = comandos(&suspendida)
        .invitar(&plataforma, E1, datos("rosa@renaser.pe", "google"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::EmpresaSuspendida);
}

#[tokio::test]
async fn admin_plataforma_invita_aunque_no_sea_de_la_empresa() {
    let m = mundo();
    let admin = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    let v = comandos(&m)
        .invitar(&admin, E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    assert_eq!(v.invitado_por, None);
}

#[tokio::test]
async fn los_datos_malos_se_rechazan_antes_de_guardar() {
    let m = mundo();
    for (correo, acceso, campo) in [
        ("rosa", "google", "correo"),
        ("rosa@renaser.pe", "huella", "acceso"),
    ] {
        match comandos(&m)
            .invitar(&administrador(), E1, datos(correo, acceso))
            .await
            .unwrap_err()
        {
            ErrorInvitaciones::DatoInvalido(e) => assert_eq!(e.campo, campo),
            otro => panic!("{otro:?}"),
        }
    }
    assert!(m.invitaciones.lock().unwrap().is_empty());
}

#[tokio::test]
async fn una_segunda_pendiente_o_alguien_que_ya_es_miembro_se_rechazan() {
    let m = mundo();
    let c = comandos(&m);
    c.invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    let r = c
        .invitar(&administrador(), E1, datos("ROSA@renaser.pe", "google"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::YaHayPendiente);
    m.miembros.lock().unwrap().push((E1, "juan@renaser.pe".into()));
    let r = c
        .invitar(&administrador(), E1, datos("juan@renaser.pe", "google"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::YaEsMiembro);
}

// Si Keycloak o el correo fallan, la invitación ya está guardada y «reenviar» lo repite.
#[tokio::test]
async fn si_keycloak_falla_la_invitacion_queda_pendiente_y_reenviar_la_completa() {
    let m = mundo();
    let c = comandos(&m);
    *m.falla_cuentas.lock().unwrap() = Some(ErrorCuentas::NoDisponible);
    let r = c
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "contrasena"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::EnvioFallido);
    assert!(
        m.correos.lock().unwrap().is_empty(),
        "sin cuenta no se manda el correo"
    );
    let id = m.invitaciones.lock().unwrap()[0].invitacion.id;
    *m.falla_cuentas.lock().unwrap() = None;
    m.avanzar(ESPERA_ENTRE_ENVIOS);
    let v = c.reenviar(&administrador(), E1, id).await.unwrap();
    assert_eq!((v.estado, v.envios), ("pendiente", 2));
    assert_eq!(m.cuentas.lock().unwrap().len(), 1);
    assert_eq!(m.correos.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn sin_cuenta_de_servicio_con_contrasena_es_un_error_propio_y_con_google_no() {
    let m = mundo();
    *m.falla_cuentas.lock().unwrap() = Some(ErrorCuentas::NoConfigurada);
    let c = comandos(&m);
    let r = c
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "contrasena"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::CuentasNoConfiguradas);
    c.invitar(&administrador(), E1, datos("juan@renaser.pe", "google"))
        .await
        .unwrap();
}

#[tokio::test]
async fn si_el_correo_no_se_encola_sale_el_error_pero_la_invitacion_queda() {
    let m = mundo();
    *m.falla_correo.lock().unwrap() = true;
    let r = comandos(&m)
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::EnvioFallido);
    assert_eq!(m.invitaciones.lock().unwrap().len(), 1);
}

// Aceptación: 013-R6
#[tokio::test]
async fn reenviar_cambia_el_token_anula_el_anterior_y_renueva_el_plazo() {
    let m = mundo();
    let c = comandos(&m);
    let v = c
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    let viejo = m.token();
    m.avanzar(Duration::days(3));
    let r = c.reenviar(&administrador(), E1, v.id).await.unwrap();
    assert_eq!(r.envios, 2);
    assert_eq!(r.expira_en, t0() + Duration::days(3) + VIGENCIA_INVITACION);
    assert_ne!(m.token(), viejo);
    // El anterior ya no sirve (Seguridad); el nuevo sí.
    let anterior = c.aceptar(Some("rosa@renaser.pe"), &viejo).await;
    assert_eq!(anterior.unwrap_err(), ErrorInvitaciones::NoValida);
    c.aceptar(Some("rosa@renaser.pe"), &m.token()).await.unwrap();
    assert_eq!(m.anotadas(), vec!["invitar", "reenviar", "aceptar"]);
}

// Aceptación: 013-R6
#[tokio::test]
async fn anular_deja_la_invitacion_sin_borrarla_y_su_enlace_no_sirve() {
    let m = mundo();
    let c = comandos(&m);
    let v = c
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    let a = c.anular(&administrador(), E1, v.id).await.unwrap();
    assert_eq!(a.estado, "anulada");
    assert_eq!(m.invitaciones.lock().unwrap().len(), 1);
    let r = c.aceptar(Some("rosa@renaser.pe"), &m.token()).await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::NoValida);
    // Lo anulado ya no se reenvía ni se vuelve a anular.
    assert_eq!(
        c.reenviar(&administrador(), E1, v.id).await.unwrap_err(),
        ErrorInvitaciones::NoPendiente
    );
    assert_eq!(
        c.anular(&administrador(), E1, v.id).await.unwrap_err(),
        ErrorInvitaciones::NoPendiente
    );
}

// Seguridad: reenviar y anular exigen el permiso, y la invitación de otra empresa no existe.
#[tokio::test]
async fn reenviar_y_anular_exigen_permiso_y_no_ven_lo_ajeno() {
    let m = mundo();
    let c = comandos(&m);
    let v = c
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    let sin_permiso = miembro(E1, &[Permiso::PersonasVer]);
    assert_eq!(
        c.reenviar(&sin_permiso, E1, v.id).await.unwrap_err(),
        ErrorInvitaciones::SinPermiso
    );
    assert_eq!(
        c.anular(&sin_permiso, E1, v.id).await.unwrap_err(),
        ErrorInvitaciones::SinPermiso
    );
    // Un administrador de la empresa 2 no ve la de la 1: ni por su empresa ni por la de ella.
    let otro = miembro(E2, &[Permiso::InvitacionesManejar]);
    assert_eq!(
        c.anular(&otro, E1, v.id).await.unwrap_err(),
        ErrorInvitaciones::EmpresaNoExiste
    );
    assert_eq!(
        c.anular(&otro, E2, v.id).await.unwrap_err(),
        ErrorInvitaciones::NoExiste
    );
    assert_eq!(m.anotadas(), vec!["invitar"]);
}

// Aceptación: 013-R7
#[tokio::test]
async fn aceptar_con_el_mismo_correo_crea_la_membresia_con_el_rol() {
    let m = mundo();
    let c = comandos(&m);
    c.invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    let a = c.aceptar(Some("Rosa@Renaser.pe"), &m.token()).await.unwrap();
    assert_eq!(a.empresa_id, E1);
    assert_eq!(a.miembro.correo, "rosa@renaser.pe");
    assert_eq!(a.miembro.estado, "activa");
    assert_eq!(m.anotadas(), vec!["invitar", "aceptar"]);
}

// Seguridad (013-R7): vencido, usado, anulado, de otro correo, sin correo verificado y desconocido dan el MISMO error.
#[tokio::test]
async fn aceptar_lo_que_no_sirve_da_siempre_el_mismo_error() {
    let m = mundo();
    let c = comandos(&m);
    let v = c
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    let token = m.token();
    // Otro correo y sin correo verificado.
    assert_eq!(
        c.aceptar(Some("otra@renaser.pe"), &token).await.unwrap_err(),
        ErrorInvitaciones::NoValida
    );
    assert_eq!(
        c.aceptar(None, &token).await.unwrap_err(),
        ErrorInvitaciones::NoValida
    );
    // Token que no existe.
    assert_eq!(
        c.aceptar(Some("rosa@renaser.pe"), "no-existe").await.unwrap_err(),
        ErrorInvitaciones::NoValida
    );
    // Vencido: justo en su plazo ya no sirve.
    m.avanzar(VIGENCIA_INVITACION);
    assert_eq!(
        c.aceptar(Some("rosa@renaser.pe"), &token).await.unwrap_err(),
        ErrorInvitaciones::NoValida
    );
    // Reenviada, sirve una vez; la segunda (usado) no.
    c.reenviar(&administrador(), E1, v.id).await.unwrap();
    let nuevo = m.token();
    c.aceptar(Some("rosa@renaser.pe"), &nuevo).await.unwrap();
    assert_eq!(
        c.aceptar(Some("rosa@renaser.pe"), &nuevo).await.unwrap_err(),
        ErrorInvitaciones::NoValida
    );
    assert_eq!(m.miembros.lock().unwrap().len(), 1, "solo una membresía");
}

#[tokio::test]
async fn si_dos_aceptan_a_la_vez_y_pierde_la_carrera_tambien_es_no_valida() {
    // El doble de `buscar` ve la invitación pendiente, pero cuando `aceptar` llega ya otra la cerró.
    #[derive(Clone)]
    struct Perdedor(Mundo);
    impl GuardarInvitacion for Perdedor {
        async fn crear(
            &self,
            a: &Autor,
            e: EmpresaId,
            d: &AltaInvitacion<'_>,
        ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
            self.0.crear(a, e, d).await
        }
        async fn reenviar(
            &self,
            a: &Autor,
            e: EmpresaId,
            i: InvitacionId,
            r: &Reenvio<'_>,
        ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
            self.0.reenviar(a, e, i, r).await
        }
        async fn anular(
            &self,
            a: &Autor,
            e: EmpresaId,
            i: InvitacionId,
        ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
            self.0.anular(a, e, i).await
        }
        async fn aceptar(
            &self,
            _: &Invitacion,
            _: &str,
            _: OffsetDateTime,
        ) -> Result<Miembro, ErrorGuardarInvitacion> {
            Err(ErrorGuardarInvitacion::NoPendiente)
        }
    }
    let m = mundo();
    let c = ServicioComandosInvitaciones::nuevo(
        Perdedor(m.clone()),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
        m.clone(),
    );
    c.invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    assert_eq!(
        c.aceptar(Some("rosa@renaser.pe"), &m.token()).await.unwrap_err(),
        ErrorInvitaciones::NoValida
    );
}

#[tokio::test]
async fn aceptar_en_una_empresa_suspendida_o_siendo_ya_miembro_no_entra() {
    let m = mundo();
    let c = comandos(&m);
    c.invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    m.empresas.lock().unwrap().insert(E1, EstadoEmpresa::Suspendida);
    assert_eq!(
        c.aceptar(Some("rosa@renaser.pe"), &m.token()).await.unwrap_err(),
        ErrorInvitaciones::NoValida
    );
}

// Aceptación: 013-R5
#[tokio::test]
async fn las_pendientes_se_listan_con_permiso_y_solo_las_de_la_empresa() {
    let m = mundo();
    let c = comandos(&m);
    c.invitar(&administrador(), E1, datos("rosa@renaser.pe", "google"))
        .await
        .unwrap();
    c.invitar(
        &miembro(E2, &[Permiso::InvitacionesManejar]),
        E2,
        datos("juan@renaser.pe", "google"),
    )
    .await
    .unwrap();
    let q = ServicioConsultasInvitaciones::nuevo(m.clone(), m.clone());
    let lista = q.pendientes(&administrador(), E1).await.unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].correo, "rosa@renaser.pe");
    // Seguridad: sin el permiso, 403; de otra empresa, 404.
    let sin = miembro(E1, &[Permiso::PersonasVer]);
    assert_eq!(
        q.pendientes(&sin, E1).await.unwrap_err(),
        ErrorInvitaciones::SinPermiso
    );
    let ajeno = miembro(E2, &[Permiso::InvitacionesManejar]);
    assert_eq!(
        q.pendientes(&ajeno, E1).await.unwrap_err(),
        ErrorInvitaciones::EmpresaNoExiste
    );
    // El estado visible de una vencida.
    m.avanzar(VIGENCIA_INVITACION);
    assert_eq!(
        q.pendientes(&administrador(), E1).await.unwrap()[0].estado,
        "vencida"
    );
}

#[test]
fn los_dobles_cumplen_el_mismo_contrato_de_correo_y_nombre() {
    // El correo y el nombre del dominio son los que guarda el doble: sin esto una prueba pasaría por otra razón.
    assert_eq!(Correo::nuevo("A@B.pe").unwrap().como_texto(), "a@b.pe");
    assert!(NombrePersona::nuevo("Rosa Quispe").is_ok());
    assert_eq!(
        AccesoInvitado::desde_texto("google").unwrap(),
        AccesoInvitado::Google
    );
}

/// El rol de Administrador de las pruebas de #45 y de 013-R14.
const ROL_ADMIN: RolId = RolId::desde(Uuid::from_u128(60));

/// Un mundo donde el rol 60 es el Administrador (del sistema) y el 61, un rol que se llama igual pero NO es del sistema.
fn mundo_con_administrador() -> Mundo {
    mundo().con_rol(ROL_ADMIN, ROL_ADMINISTRADOR, true).con_rol(
        RolId::desde(Uuid::from_u128(61)),
        ROL_ADMINISTRADOR,
        false,
    )
}

fn con_rol(rol_id: RolId, correo: &str) -> InvitarPersona {
    InvitarPersona {
        rol_id,
        ..datos(correo, "google")
    }
}

/// Alguien con `invitaciones:manejar` que es el Administrador activo de E1.
fn administrador_de_la_empresa() -> Actor {
    let mut a = administrador();
    a.membresias[0].rol = ROL_ADMINISTRADOR.into();
    a
}

// Aceptación: 013-R13
// Seguridad: quien solo tiene invitaciones:manejar no invita a nadie como Administrador (issue #45).
#[tokio::test]
async fn quien_solo_maneja_invitaciones_no_invita_como_administrador() {
    let m = mundo_con_administrador();
    let c = comandos(&m);
    // Los demás roles sí los invita.
    c.invitar(&administrador(), E1, datos("ana@renaser.pe", "google"))
        .await
        .unwrap();
    // El camino que falla: no guarda, no prepara cuenta de Keycloak ni manda correo.
    let (guardadas, cuentas, correos) = (
        m.anotadas().len(),
        m.cuentas.lock().unwrap().len(),
        m.correos.lock().unwrap().len(),
    );
    let r = c
        .invitar(&administrador(), E1, con_rol(ROL_ADMIN, "luis@renaser.pe"))
        .await;
    assert_eq!(r.unwrap_err(), ErrorInvitaciones::SoloAdministrador);
    assert_eq!(
        (
            m.anotadas().len(),
            m.cuentas.lock().unwrap().len(),
            m.correos.lock().unwrap().len()
        ),
        (guardadas, cuentas, correos)
    );
    // El Administrador de la empresa y admin-plataforma sí lo invitan, y la vista trae el dato real del rol.
    let plataforma = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    for (quien, correo) in [
        (administrador_de_la_empresa(), "jefa@renaser.pe"),
        (plataforma, "jefe@renaser.pe"),
    ] {
        let v = c.invitar(&quien, E1, con_rol(ROL_ADMIN, correo)).await.unwrap();
        assert_eq!(v.rol.nombre, ROL_ADMINISTRADOR);
        assert!(v.rol.es_sistema);
    }
    // Un Administrador suspendido ya no lo es: no puede.
    let mut suspendido = administrador_de_la_empresa();
    suspendido.membresias[0].activa = false;
    assert!(
        c.invitar(&suspendido, E1, con_rol(ROL_ADMIN, "zoe@renaser.pe"))
            .await
            .is_err()
    );
    // Un rol que se llama «Administrador» pero no es del sistema no pasa por el Administrador (ni lo bloquea).
    let falso = c
        .invitar(
            &administrador(),
            E1,
            con_rol(RolId::desde(Uuid::from_u128(61)), "eva@renaser.pe"),
        )
        .await
        .unwrap();
    assert!(
        !falso.rol.es_sistema,
        "la vista trae el dato real del rol, no un false fijo"
    );
}

// Aceptación: 013-R14
// Seguridad: el reenvío tiene tope de 5 envíos y un minuto de espera, y al pasarse no sale correo ni cuenta de Keycloak.
#[tokio::test]
async fn reenviar_tiene_tope_de_cinco_envios_y_un_minuto_entre_envios() {
    let m = mundo();
    let c = comandos(&m);
    let v = c
        .invitar(&administrador(), E1, datos("rosa@renaser.pe", "contrasena"))
        .await
        .unwrap();
    // Al instante, no: el primer envío fue hace menos de un minuto.
    let sin_salir = |m: &Mundo| (m.correos.lock().unwrap().len(), m.cuentas.lock().unwrap().len());
    assert_eq!(sin_salir(&m), (1, 1));
    let r = c.reenviar(&administrador(), E1, v.id).await;
    assert_eq!(
        r.unwrap_err(),
        ErrorInvitaciones::Tope(TopeDeCorreo::EnvioMuyReciente)
    );
    assert_eq!(sin_salir(&m), (1, 1));
    // Con un minuto de espera, el segundo, el tercero, el cuarto y el quinto envío pasan…
    for esperado in 2..=MAX_ENVIOS_POR_INVITACION {
        m.avanzar(ESPERA_ENTRE_ENVIOS);
        assert_eq!(
            c.reenviar(&administrador(), E1, v.id).await.unwrap().envios,
            esperado
        );
    }
    let al_tope = sin_salir(&m);
    assert_eq!(al_tope, (5, 5));
    // …y el sexto no, por mucho que se espere: no sale nada.
    m.avanzar(Duration::days(1));
    let r = c.reenviar(&administrador(), E1, v.id).await;
    assert_eq!(
        r.unwrap_err(),
        ErrorInvitaciones::Tope(TopeDeCorreo::DemasiadosEnvios)
    );
    assert_eq!(sin_salir(&m), al_tope);
}

// Aceptación: 013-R14
// Seguridad: una empresa crea como máximo 50 invitaciones por día, y al pasarse no sale correo ni cuenta de Keycloak.
#[tokio::test]
async fn una_empresa_crea_como_maximo_cincuenta_invitaciones_por_dia() {
    let m = mundo();
    let c = comandos(&m);
    for n in 0..MAX_INVITACIONES_POR_VENTANA {
        c.invitar(
            &administrador(),
            E1,
            datos(&format!("p{n}@renaser.pe"), "contrasena"),
        )
        .await
        .unwrap();
    }
    let salidas = (m.correos.lock().unwrap().len(), m.cuentas.lock().unwrap().len());
    let r = c
        .invitar(&administrador(), E1, datos("una-mas@renaser.pe", "contrasena"))
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorInvitaciones::Tope(TopeDeCorreo::DemasiadasInvitaciones)
    );
    assert_eq!(
        (m.correos.lock().unwrap().len(), m.cuentas.lock().unwrap().len()),
        salidas
    );
    // Otra empresa no se ve afectada, y pasadas las 24 horas la primera vuelve a poder.
    c.invitar(
        &miembro(E2, &[Permiso::InvitacionesManejar]),
        E2,
        datos("otra@renaser.pe", "google"),
    )
    .await
    .unwrap();
    m.avanzar(VENTANA_DE_INVITACIONES + Duration::seconds(1));
    c.invitar(&administrador(), E1, datos("una-mas@renaser.pe", "google"))
        .await
        .unwrap();
}
