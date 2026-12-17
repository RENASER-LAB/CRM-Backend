//! El registro desde una landing (spec 027) con dobles en memoria que cumplen el mismo contrato que PostgreSQL y que contactos.
//! Cada regla con su camino que debe fallar. Los ids `027-A#` son los escenarios de la spec 027.
#![allow(clippy::unwrap_used)]

use kernel::{
    ActorTipo, Autor, CanalConsentimiento, CoberturaConsentimiento, ContactoId, EmpresaId, ErrorAlmacen,
    FinalidadConsentimiento, LeadId, MarcaId, OportunidadId, PreguntaId, UsuarioId,
};
use seguimiento_api::{
    ConsentimientoLanding, ErrorRegistro, OrigenLanding, RegistrarDesdeLanding, RegistroLanding,
    RespuestaLanding, ViaLead,
};
use seguimiento_application::ServicioComandosSeguimiento;
use seguimiento_application::ports::outbound::{
    AceptacionParaContactos, AceptarEnContactos, ConsultaAsesores, ConsultaEmpresa, ConsultaMarca,
    ErrorAceptarContacto, EstadoEmpresa, GuardarLeadDeLanding, LeadGuardado, Reloj, ZONA_POR_DEFECTO,
};
use seguimiento_domain::{NuevoLead, Origen};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xb));
const SUSPENDIDA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xc));
const NO_EXISTE: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xd));
const WHATSAPP: CoberturaConsentimiento = CoberturaConsentimiento {
    finalidad: FinalidadConsentimiento::Promociones,
    canal: CanalConsentimiento::Whatsapp,
};
const CORREO: CoberturaConsentimiento = CoberturaConsentimiento {
    finalidad: FinalidadConsentimiento::Promociones,
    canal: CanalConsentimiento::Email,
};
const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0x1));
const OTRA_MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0x2));

#[derive(Clone, Copy)]
struct RelojFijo;

impl Reloj for RelojFijo {
    fn ahora(&self) -> OffsetDateTime {
        OffsetDateTime::UNIX_EPOCH
    }
}

/// Nadie es asesor: el registro desde una landing no asigna a nadie.
#[derive(Clone)]
struct Nadie;

impl ConsultaAsesores for Nadie {
    async fn esta_activo(&self, _: EmpresaId, _: UsuarioId) -> Result<bool, ErrorAlmacen> {
        Ok(false)
    }
}

#[derive(Clone)]
struct Empresas;

impl ConsultaEmpresa for Empresas {
    async fn estado(&self, e: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(match e {
            x if x == A || x == B => Some(EstadoEmpresa::Activa),
            x if x == SUSPENDIDA => Some(EstadoEmpresa::Suspendida),
            _ => None,
        })
    }

    async fn zona_horaria(&self, _: EmpresaId) -> Result<String, ErrorAlmacen> {
        Ok(ZONA_POR_DEFECTO.to_owned())
    }
}

impl ConsultaMarca for Empresas {
    /// Como empresas: solo existen `MARCA` y `OTRA_MARCA`, y solo en las empresas A y B (en cualquier otra, o con otra marca, no).
    async fn existe(&self, e: EmpresaId, m: MarcaId) -> Result<bool, ErrorAlmacen> {
        Ok((e == A || e == B) && (m == MARCA || m == OTRA_MARCA))
    }
}

/// Lo que guardó contactos: los contactos por (empresa, teléfono), y la aceptación de cada uno.
#[derive(Default)]
struct EstadoContactos {
    contactos: HashMap<(EmpresaId, String), ContactoId>,
    aceptaciones: Vec<(ContactoId, AceptacionParaContactos)>,
}

#[derive(Clone, Default)]
struct Contactos(Arc<Mutex<EstadoContactos>>);

impl Contactos {
    fn cuantos(&self) -> usize {
        self.0.lock().unwrap().contactos.len()
    }

    fn aceptaciones(&self) -> Vec<(ContactoId, AceptacionParaContactos)> {
        self.0.lock().unwrap().aceptaciones.clone()
    }
}

impl AceptarEnContactos for Contactos {
    /// Como contactos: el teléfono es E.164 (empieza con `+`), el mismo teléfono en la misma empresa es el mismo contacto y se
    /// agrega la aceptación (también a quien se había dado de baja), todo en una sola operación.
    async fn aceptar_desde_landing(
        &self,
        e: EmpresaId,
        tel: &str,
        a: AceptacionParaContactos,
    ) -> Result<ContactoId, ErrorAceptarContacto> {
        if !tel.starts_with('+') {
            return Err(ErrorAceptarContacto::TelefonoInvalido);
        }
        let mut s = self.0.lock().unwrap();
        let n = s.contactos.len() as u128 + 1;
        let id = *s
            .contactos
            .entry((e, tel.to_owned()))
            .or_insert_with(|| ContactoId::desde(Uuid::from_u128(0x100 + n)));
        s.aceptaciones.push((id, a));
        Ok(id)
    }
}

/// La clave de un lead guardado: empresa, origen e id externo.
type ClaveLead = (EmpresaId, &'static str, String);

#[derive(Default)]
struct EstadoLeads {
    /// (empresa, origen, id_externo) → lo guardado.
    leads: HashMap<ClaveLead, LeadGuardado>,
    respuestas: Vec<(LeadId, PreguntaId, String)>,
    /// Oportunidades abiertas por (empresa, contacto, marca) con su número de tareas.
    abiertas: HashMap<(EmpresaId, ContactoId, MarcaId), (OportunidadId, usize)>,
    anotaciones: Vec<(ActorTipo, Option<UsuarioId>)>,
    contador: u128,
}

#[derive(Clone, Default)]
struct Leads(Arc<Mutex<EstadoLeads>>);

impl Leads {
    fn leads(&self) -> usize {
        self.0.lock().unwrap().leads.len()
    }

    fn oportunidades(&self) -> Vec<(OportunidadId, usize)> {
        self.0.lock().unwrap().abiertas.values().copied().collect()
    }
}

impl GuardarLeadDeLanding for Leads {
    async fn buscar_registrado(
        &self,
        e: EmpresaId,
        o: Origen,
        id: &str,
    ) -> Result<Option<LeadGuardado>, ErrorAlmacen> {
        let s = self.0.lock().unwrap();
        Ok(s.leads
            .get(&(e, o.como_texto(), id.to_owned()))
            .map(|g| LeadGuardado { nuevo: false, ..*g }))
    }

    /// Como PostgreSQL: el `id_externo` repetido devuelve el que ya estaba y una sola abierta por contacto y marca se reusa.
    async fn registrar(
        &self,
        autor: &Autor,
        e: EmpresaId,
        contacto: ContactoId,
        n: &NuevoLead,
    ) -> Result<LeadGuardado, ErrorAlmacen> {
        let mut s = self.0.lock().unwrap();
        let clave = (e, n.origen.como_texto(), n.id_externo.clone());
        if let Some(g) = s.leads.get(&clave) {
            return Ok(LeadGuardado { nuevo: false, ..*g });
        }
        s.contador += 1;
        let lead = LeadId::desde(Uuid::from_u128(0x200 + s.contador));
        let nueva = (
            OportunidadId::desde(Uuid::from_u128(0x300 + s.contador)),
            n.tareas.len(),
        );
        let (oportunidad, _) = *s.abiertas.entry((e, contacto, n.marca)).or_insert(nueva);
        for (p, r) in &n.respuestas {
            s.respuestas.push((lead, *p, r.clone()));
        }
        let g = LeadGuardado {
            contacto,
            lead,
            oportunidad,
            nuevo: true,
        };
        s.leads.insert(clave, g);
        s.anotaciones.push((autor.tipo(), autor.usuario()));
        Ok(g)
    }
}

type Servicio = ServicioComandosSeguimiento<Leads, Empresas, RelojFijo, Contactos, Nadie>;

struct Mundo {
    s: Servicio,
    leads: Leads,
    contactos: Contactos,
}

fn mundo() -> Mundo {
    let (leads, contactos) = (Leads::default(), Contactos::default());
    Mundo {
        s: ServicioComandosSeguimiento::nuevo(leads.clone(), Empresas, RelojFijo, contactos.clone(), Nadie),
        leads,
        contactos,
    }
}

fn registro(id: &str, telefono: &str) -> RegistroLanding {
    RegistroLanding {
        id_externo: id.into(),
        via: ViaLead::Landing,
        marca_id: MARCA,
        campana_id: None,
        producto_id: None,
        codigo_campana: Some("abc12345".into()),
        nombre: "Ana Pérez".into(),
        telefono: telefono.into(),
        correo: Some("ana@correo.com".into()),
        consentimiento: ConsentimientoLanding {
            version: "2026-11-v1".into(),
            texto: "Autorizo a RENASER a escribirme.".into(),
            ip: Some("203.0.113.9".parse().unwrap()),
            otorgado: true,
            cubre: vec![WHATSAPP],
        },
        origen: OrigenLanding {
            utm_source: Some("meta".into()),
            ..OrigenLanding::default()
        },
        respuestas: vec![RespuestaLanding {
            pregunta_id: PreguntaId::desde(Uuid::from_u128(0x41)),
            valores: vec!["Lima".into()],
        }],
        calificado: Some(true),
        puntaje: Some(7),
    }
}

#[tokio::test]
async fn un_registro_completo_crea_contacto_consentimiento_lead_y_oportunidad() {
    // Aceptación: 027-A1
    let m = mundo();
    let r = m.s.registrar(A, registro("reg-1", "+51987654321")).await.unwrap();
    assert!(r.nuevo);
    assert_eq!((m.contactos.cuantos(), m.leads.leads()), (1, 1));
    let acept = m.contactos.aceptaciones();
    assert_eq!(acept.len(), 1);
    assert_eq!(acept[0].0, r.contacto);
    let a = &acept[0].1;
    assert_eq!(
        (a.version.as_str(), a.nombre.as_str()),
        ("2026-11-v1", "Ana Pérez")
    );
    assert_eq!(a.ip, Some("203.0.113.9".parse().unwrap()));
    assert_eq!(
        m.leads.oportunidades(),
        vec![(r.oportunidad, 4)],
        "cuatro tareas de cadencia"
    );
    let s = m.leads.0.lock().unwrap();
    assert_eq!(s.respuestas.len(), 1);
    assert_eq!(
        s.anotaciones,
        vec![(ActorTipo::Sistema, None)],
        "el autor es el sistema"
    );
}

#[tokio::test]
async fn sin_consentimiento_no_se_crea_nada_ni_el_contacto() {
    // Aceptación: 027-A2
    // Seguridad: sin la casilla marcada no se guarda a nadie, aunque lo demás esté perfecto.
    let m = mundo();
    let mut r = registro("reg-1", "+51987654321");
    r.consentimiento.otorgado = false;
    assert_eq!(
        m.s.registrar(A, r).await.unwrap_err(),
        ErrorRegistro::SinConsentimiento
    );
    assert_eq!(
        (
            m.contactos.cuantos(),
            m.leads.leads(),
            m.contactos.aceptaciones().len()
        ),
        (0, 0, 0)
    );
}

#[tokio::test]
async fn repetir_el_id_externo_devuelve_lo_mismo_sin_crear_nada_mas() {
    // Aceptación: 027-A4
    let m = mundo();
    let uno = m.s.registrar(A, registro("reg-1", "+51987654321")).await.unwrap();
    let dos = m.s.registrar(A, registro("reg-1", "+51987654321")).await.unwrap();
    assert!(uno.nuevo && !dos.nuevo);
    assert_eq!(
        (uno.contacto, uno.lead, uno.oportunidad),
        (dos.contacto, dos.lead, dos.oportunidad)
    );
    assert_eq!(
        (
            m.contactos.cuantos(),
            m.leads.leads(),
            m.contactos.aceptaciones().len()
        ),
        (1, 1, 1)
    );
    // Con otra vía, el mismo id_externo es otro lead: la restricción de la base es (empresa, origen, id_externo).
    let mut meta = registro("reg-1", "+51987654321");
    meta.via = ViaLead::FormularioMeta;
    assert!(m.s.registrar(A, meta).await.unwrap().nuevo);
}

#[tokio::test]
async fn otro_registro_de_la_misma_persona_reusa_la_oportunidad_abierta_de_esa_marca() {
    // Aceptación: 027-A5
    let m = mundo();
    let uno = m.s.registrar(A, registro("reg-1", "+51987654321")).await.unwrap();
    let dos = m.s.registrar(A, registro("reg-2", "+51987654321")).await.unwrap();
    assert!(dos.nuevo, "es un lead nuevo");
    assert_eq!(dos.oportunidad, uno.oportunidad, "se reusa la abierta");
    assert_ne!(dos.lead, uno.lead);
    assert_eq!(m.leads.oportunidades().len(), 1);
    let mut otra = registro("reg-3", "+51987654321");
    otra.marca_id = OTRA_MARCA;
    let tres = m.s.registrar(A, otra).await.unwrap();
    assert_ne!(tres.oportunidad, uno.oportunidad, "otra marca, otra oportunidad");
}

#[tokio::test]
async fn una_empresa_que_no_existe_o_esta_suspendida_no_guarda_nada() {
    // Aceptación: 027-A6
    // Seguridad: el mismo teléfono en otra empresa es otro contacto y una empresa que no sirve no recibe nada.
    let m = mundo();
    for e in [SUSPENDIDA, NO_EXISTE] {
        assert_eq!(
            m.s.registrar(e, registro("reg-1", "+51987654321"))
                .await
                .unwrap_err(),
            ErrorRegistro::EmpresaNoDisponible
        );
    }
    assert_eq!((m.contactos.cuantos(), m.leads.leads()), (0, 0));
    let en_a = m.s.registrar(A, registro("reg-1", "+51987654321")).await.unwrap();
    let en_b = m.s.registrar(B, registro("reg-1", "+51987654321")).await.unwrap();
    assert!(en_b.nuevo, "el mismo id_externo en otra empresa no choca");
    assert_ne!(en_a.contacto, en_b.contacto);
    assert_ne!(en_a.lead, en_b.lead);
}

#[tokio::test]
async fn un_dato_malo_dice_su_campo_y_no_deja_ni_el_contacto() {
    // Aceptación: 027-A7
    // Seguridad: lo que no valida no llega a contactos ni a la base.
    let m = mundo();
    let casos: Vec<(RegistroLanding, &str)> = vec![
        (
            RegistroLanding {
                id_externo: String::new(),
                ..registro("x", "+51987654321")
            },
            "id_externo",
        ),
        (
            RegistroLanding {
                nombre: "A".into(),
                ..registro("x", "+51987654321")
            },
            "nombre",
        ),
        (
            RegistroLanding {
                correo: Some("roto".into()),
                ..registro("x", "+51987654321")
            },
            "correo",
        ),
        (
            RegistroLanding {
                nombre: "'; DROP TABLE leads; --".repeat(1_000),
                ..registro("x", "+51987654321")
            },
            "nombre",
        ),
        (registro("x", "987654321"), "telefono"),
        (
            RegistroLanding {
                consentimiento: ConsentimientoLanding {
                    cubre: vec![],
                    ..registro("x", "+51987654321").consentimiento
                },
                ..registro("x", "+51987654321")
            },
            "cubre",
        ),
    ];
    for (r, campo) in casos {
        assert_eq!(
            m.s.registrar(A, r).await.unwrap_err(),
            ErrorRegistro::DatoInvalido { campo },
            "{campo}"
        );
    }
    assert_eq!((m.contactos.cuantos(), m.leads.leads()), (0, 0));
}

#[tokio::test]
async fn lo_que_cubre_el_texto_llega_a_contactos_tal_como_vino() {
    // Aceptación: 027-A14
    let m = mundo();
    let mut r = registro("reg-1", "+51987654321");
    r.consentimiento.cubre = vec![WHATSAPP, CORREO];
    m.s.registrar(A, r).await.unwrap();
    let (_, aceptacion) = m.contactos.aceptaciones().remove(0);
    assert_eq!(aceptacion.cubre, vec![WHATSAPP, CORREO]);
}

#[tokio::test]
async fn la_aceptacion_no_imprime_datos_personales_en_su_debug() {
    // Seguridad: un `{:?}` perdido en una traza o un error no filtra el texto aceptado, la IP, el nombre ni el correo.
    let m = mundo();
    let mut r = registro("reg-1", "+51987654321");
    r.nombre = "Ana Pérez Secreta".into();
    r.correo = Some("secreto@correo.com".into());
    m.s.registrar(A, r).await.unwrap();
    let (_, aceptacion) = m.contactos.aceptaciones().remove(0);
    let impreso = format!("{aceptacion:?}");
    for dato in [
        "Secreta",
        "secreto@correo.com",
        "203.0.113.9",
        "Autorizo a RENASER",
    ] {
        assert!(!impreso.contains(dato), "{dato} salió en {impreso}");
    }
    assert!(impreso.contains("2026-11-v1"));
}

#[tokio::test]
async fn una_marca_que_no_es_de_la_empresa_es_dato_invalido_y_no_deja_nada() {
    // Aceptación: 027-A16
    // Seguridad: una marca de otra empresa (o inexistente) no recibe oportunidades de esta.
    let m = mundo();
    let mut r = registro("reg-1", "+51987654321");
    r.marca_id = MarcaId::desde(Uuid::from_u128(0x99));
    assert_eq!(
        m.s.registrar(A, r).await.unwrap_err(),
        ErrorRegistro::DatoInvalido { campo: "marca_id" }
    );
    assert_eq!(
        (
            m.contactos.cuantos(),
            m.leads.leads(),
            m.contactos.aceptaciones().len()
        ),
        (0, 0, 0)
    );
}
