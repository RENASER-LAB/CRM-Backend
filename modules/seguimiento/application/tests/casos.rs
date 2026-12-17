//! Pruebas de los casos de uso de seguimiento con dobles en memoria. Cada regla con su camino que debe fallar.
// En los ayudantes de prueba, un unwrap que falla es la prueba que falla.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Almacen, Contactos, Empresas, Lectura, Marcas, Personas, RelojFijo};
use kernel::{
    Actor, ActorTipo, ContactoId, EmpresaId, Limite, MarcaId, MarcasVisibles, Membresia, OportunidadId,
    Permiso, TareaId, UsuarioId, Version,
};
use seguimiento_api::{ErrorInteraccionDelBot, RegistrarInteraccionDelBot};
use seguimiento_application::ports::outbound::{
    BandejaLeida, EntradaLeida, EstadoEmpresa, FichaLeida, TareaLeida,
};
use seguimiento_application::{
    Alcance, AtencionVista, CambiarAsesor, ComandosSeguimiento, ConsultasSeguimiento, ContactoVista,
    CrearOportunidad, ErrorSeguimiento, FiltroBandeja, FiltroKanban, LeadVista, MoverDeEtapa, PestanasVista,
    RegistrarInteraccion, ServicioComandosSeguimiento, ServicioConsultasSeguimiento,
};
use seguimiento_domain::{CanalTarea, EstadoAtencion, Etapa, Origen, VentanaDelDia};
use time::{Date, Duration, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};
use uuid::Uuid;

const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xb));
const SUSPENDIDA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xc));
const NO_EXISTE: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xd));
const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0x77));
const TELEFONO: &str = "+51987654321";

/// El lunes 23/11/2026 a las 10:00 en Lima, la hora fija de las pruebas.
fn ahora() -> OffsetDateTime {
    let fecha = Date::from_calendar_date(2026, Month::November, 23).unwrap();
    PrimitiveDateTime::new(fecha, Time::from_hms(10, 0, 0).unwrap())
        .assume_offset(UtcOffset::from_hms(-5, 0, 0).unwrap())
}

fn persona(n: u128) -> UsuarioId {
    UsuarioId::desde(Uuid::from_u128(0x1000 + n))
}

/// Una persona con membresía activa en A y justo esos permisos.
fn actor(n: u128, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(persona(n)),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: A,
            rol: "Rol".into(),
            permisos: permisos.to_vec(),
            activa: true,
        }],
    }
}

/// Un asesor: ve y maneja su seguimiento (Marketing y Atención al cliente).
fn asesor(n: u128) -> Actor {
    actor(n, &[Permiso::SeguimientoVer, Permiso::SeguimientoManejar])
}

/// Quien ve todo (Gerencia, Coordinación de marketing y Administrador).
fn gerencia() -> Actor {
    actor(
        9,
        &[
            Permiso::SeguimientoVer,
            Permiso::SeguimientoManejar,
            Permiso::SeguimientoVerTodo,
        ],
    )
}

fn admin_plataforma() -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    }
}

type Comandos = ServicioComandosSeguimiento<Almacen, Empresas, RelojFijo, Contactos, Personas, Marcas>;
type Consultas = ServicioConsultasSeguimiento<Almacen, Empresas, RelojFijo, Contactos, Personas, Marcas>;

/// Los dos lados sobre el mismo almacén, los mismos contactos y la misma hora.
struct Mundo {
    almacen: Almacen,
    contactos: Contactos,
    marcas: Marcas,
    c: Comandos,
    q: Consultas,
}

fn mundo() -> Mundo {
    let empresas = Empresas {
        estados: [
            (A, EstadoEmpresa::Activa),
            (B, EstadoEmpresa::Activa),
            (SUSPENDIDA, EstadoEmpresa::Suspendida),
        ]
        .into(),
        // La empresa A trabaja en la hora de Bogotá; las demás, en la de por defecto.
        zonas: [(A, "America/Bogota".to_owned())].into(),
        // Las marcas que usan las pruebas: las tres de la empresa A y, en la B, solo la primera.
        marcas: [
            (A, [MARCA, MarcaId::desde(Uuid::from_u128(0x78)), MARCA_B].into()),
            (B, [MARCA].into()),
        ]
        .into(),
    };
    let (almacen, contactos) = (Almacen::default(), Contactos::default());
    // Las personas 1 a 9 trabajan en A con la membresía activa; las demás no.
    let personas = Personas((1..=9).map(|n| (A, persona(n))).collect());
    let marcas = Marcas::default();
    Mundo {
        c: ServicioComandosSeguimiento::nuevo(
            almacen.clone(),
            empresas.clone(),
            RelojFijo(ahora()),
            contactos.clone(),
            personas.clone(),
            marcas.clone(),
        ),
        q: ServicioConsultasSeguimiento::nuevo(
            almacen.clone(),
            empresas,
            RelojFijo(ahora()),
            contactos.clone(),
            personas.clone(),
            marcas.clone(),
        ),
        almacen,
        contactos,
        marcas,
    }
}

fn crear(telefono: &str) -> CrearOportunidad {
    CrearOportunidad {
        telefono: telefono.into(),
        marca_id: MARCA,
        origen: None,
        asesor_id: None,
    }
}

fn mover(version: i32, etapa: &str, motivo: Option<&str>) -> MoverDeEtapa {
    MoverDeEtapa {
        version: Version(version),
        etapa: etapa.into(),
        motivo_perdida: motivo.map(str::to_owned),
    }
}

fn nota(oportunidad: OportunidadId, texto: &str) -> RegistrarInteraccion {
    RegistrarInteraccion {
        oportunidad_id: oportunidad,
        tipo: "nota".into(),
        texto: texto.into(),
    }
}

/// Crea una oportunidad como ese actor y devuelve su id.
async fn oportunidad_de(m: &Mundo, actor: &Actor, telefono: &str) -> OportunidadId {
    m.c.crear(actor, A, crear(telefono)).await.unwrap().oportunidad.id
}

// ---------------------------------------------------------------------------------------------------------------------
// Comandos: crear

#[tokio::test]
async fn crear_busca_o_crea_el_contacto_y_deja_la_oportunidad_en_nuevo_con_su_cadencia() {
    // Aceptación: 018-A1, 018-A2
    let m = mundo();
    let r = m.c.crear(&asesor(1), A, crear(TELEFONO)).await.unwrap();
    assert_eq!(r.contacto.telefono.as_deref(), Some(TELEFONO));
    assert_eq!(r.oportunidad.contacto_id, r.contacto.id);
    assert_eq!(
        (r.oportunidad.etapa, r.oportunidad.version),
        ("nuevo", Version(1))
    );
    assert_eq!(
        r.oportunidad.asesor_id,
        Some(persona(1)),
        "sin asesor pedido, la atiende quien la crea"
    );
    assert_eq!(r.oportunidad.atendido_en, None);
    assert_eq!(r.oportunidad.creado_en, ahora());
    let dias: Vec<_> = r.tareas.iter().map(|t| (t.paso_cadencia, t.canal)).collect();
    assert_eq!(
        dias,
        vec![
            (Some(0), "whatsapp"),
            (Some(1), "llamada"),
            (Some(3), "whatsapp"),
            (Some(7), "whatsapp")
        ]
    );
    let vencen: Vec<_> = r.tareas.iter().map(|t| t.vence_en).collect();
    assert_eq!(
        vencen,
        vec![
            ahora(),
            ahora() + Duration::days(1),
            ahora() + Duration::days(3),
            ahora() + Duration::days(7)
        ]
    );
    assert!(r.tareas.iter().all(|t| t.hecha_en.is_none()));
    assert_eq!(
        m.almacen.anotaciones(),
        vec![("crear", ActorTipo::Equipo, Some(persona(1)))]
    );
}

#[tokio::test]
async fn admin_plataforma_con_persona_pero_sin_membresia_en_la_empresa_no_queda_de_asesor() {
    // Aceptación: 018-A1
    let m = mundo();
    let mut admin = admin_plataforma();
    admin.usuario = Some(persona(77));
    let r = m.c.crear(&admin, A, crear(TELEFONO)).await.unwrap();
    assert_eq!(r.oportunidad.asesor_id, None);
}

#[tokio::test]
async fn crear_con_asesor_origen_y_para_otra_marca_reutiliza_el_contacto() {
    // Aceptación: 018-A3
    let m = mundo();
    let primera = m.c.crear(&gerencia(), A, crear(TELEFONO)).await.unwrap();
    let otra = CrearOportunidad {
        marca_id: MarcaId::desde(Uuid::from_u128(0x78)),
        origen: Some("landing".into()),
        asesor_id: Some(persona(3)),
        ..crear(TELEFONO)
    };
    let segunda = m.c.crear(&gerencia(), A, otra).await.unwrap();
    assert_eq!(
        primera.contacto.id, segunda.contacto.id,
        "la misma persona, un solo contacto"
    );
    assert_eq!(m.contactos.cuantos(A), 1);
    assert_ne!(primera.oportunidad.id, segunda.oportunidad.id);
    assert_eq!(segunda.oportunidad.asesor_id, Some(persona(3)));
    assert_eq!(m.almacen.oportunidades(A).len(), 2);
}

#[tokio::test]
async fn crear_con_datos_malos_no_crea_ni_contacto_ni_oportunidad() {
    // Aceptación: 018-A25
    let m = mundo();
    for malo in [
        "",
        "987654321",
        "+51 98",
        "+51abc12345",
        &format!("+{}", "9".repeat(100_000)),
    ] {
        let e = m.c.crear(&asesor(1), A, crear(malo)).await.unwrap_err();
        assert!(
            matches!(e, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == "telefono"),
            "{e:?}"
        );
    }
    let mal_origen = CrearOportunidad {
        origen: Some("tiktok".into()),
        ..crear(TELEFONO)
    };
    let e = m.c.crear(&asesor(1), A, mal_origen).await.unwrap_err();
    assert!(
        matches!(e, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == "origen"),
        "{e:?}"
    );
    assert_eq!(m.contactos.cuantos(A), 0, "un origen malo no deja ni el contacto");
    assert!(m.almacen.oportunidades(A).is_empty());
    assert!(m.almacen.anotaciones().is_empty());
}

/// Una marca que no es de la empresa (inexistente, o de otra empresa) es 422 `marca_id`, y no queda ni el contacto, ni la oportunidad,
/// ni la auditoría.
#[tokio::test]
async fn crear_con_una_marca_que_no_es_de_la_empresa_es_422_y_no_deja_nada() {
    // Aceptación: 018-A36
    // Seguridad: una oportunidad no se crea con la marca de otra empresa
    let m = mundo();
    let inexistente = MarcaId::desde(Uuid::from_u128(0x99));
    // La empresa B no tiene MARCA_B: es de la A.
    for marca in [inexistente, MARCA_B] {
        let e =
            m.c.crear(
                &admin_plataforma(),
                B,
                CrearOportunidad {
                    marca_id: marca,
                    ..crear(TELEFONO)
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(e, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == "marca_id"),
            "{e:?}"
        );
    }
    assert_eq!(m.contactos.cuantos(B), 0, "una marca mala no deja ni el contacto");
    assert!(m.almacen.oportunidades(B).is_empty());
    assert!(m.almacen.anotaciones().is_empty());
    // La misma marca en su empresa sí se acepta.
    m.c.crear(
        &gerencia(),
        A,
        CrearOportunidad {
            marca_id: MARCA_B,
            ..crear(TELEFONO)
        },
    )
    .await
    .unwrap();
}

/// Quien no ve todas las marcas recibe 404 con una marca que no tiene asignada, exista en su empresa, en otra o en ninguna: la
/// respuesta no dice dónde está. Con su marca asignada se crea.
#[tokio::test]
async fn crear_con_una_marca_que_la_persona_no_ve_es_404_exista_o_no() {
    // Aceptación: 018-A37
    // Seguridad: crear una oportunidad no revela si una marca existe en otra empresa
    let m = mundo();
    m.marcas.ve_solo(persona(1), &[MARCA]);
    // Una de la empresa que no le asignaron, una que no existe en ninguna y una que existe solo en otra empresa (0x78 y MARCA_B
    // existen solo en A): todas dan lo mismo.
    let inexistente = MarcaId::desde(Uuid::from_u128(0x99));
    for marca in [MARCA_B, inexistente, MarcaId::desde(Uuid::from_u128(0x78))] {
        let e =
            m.c.crear(
                &asesor(1),
                A,
                CrearOportunidad {
                    marca_id: marca,
                    ..crear(TELEFONO)
                },
            )
            .await
            .unwrap_err();
        assert_eq!(e, ErrorSeguimiento::NoExiste, "{marca:?}");
    }
    assert_eq!(m.contactos.cuantos(A), 0);
    m.c.crear(
        &asesor(1),
        A,
        CrearOportunidad {
            marca_id: MARCA,
            ..crear(TELEFONO)
        },
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn cada_comando_exige_seguimiento_manejar_y_una_empresa_activa() {
    // Aceptación: 018-A18, 018-A19
    let m = mundo();
    let solo_ver = actor(2, &[Permiso::SeguimientoVer, Permiso::SeguimientoVerTodo]);
    let id = OportunidadId::desde(Uuid::from_u128(1));
    for (nombre, e) in [
        ("crear", m.c.crear(&solo_ver, A, crear(TELEFONO)).await.err()),
        (
            "mover",
            m.c.mover_de_etapa(&solo_ver, A, id, mover(1, "contactado", None))
                .await
                .err(),
        ),
        (
            "asesor",
            m.c.cambiar_asesor(
                &solo_ver,
                A,
                id,
                CambiarAsesor {
                    version: Version(1),
                    asesor_id: None,
                },
            )
            .await
            .err(),
        ),
        (
            "tarea",
            m.c.marcar_tarea_hecha(&solo_ver, A, TareaId::desde(Uuid::from_u128(1)))
                .await
                .err(),
        ),
        (
            "interaccion",
            m.c.registrar_interaccion(&solo_ver, A, nota(id, "hola"))
                .await
                .err(),
        ),
    ] {
        assert_eq!(e, Some(ErrorSeguimiento::SinPermiso), "{nombre}");
    }
    assert_eq!(m.contactos.cuantos(A), 0, "sin permiso no se toca a contactos");
    // Un extraño, una empresa que no existe y una suspendida.
    let e = m.c.crear(&asesor(1), B, crear(TELEFONO)).await.unwrap_err();
    assert_eq!(e, ErrorSeguimiento::EmpresaNoExiste, "no es miembro de B");
    let e =
        m.c.crear(&asesor(1), NO_EXISTE, crear(TELEFONO))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorSeguimiento::EmpresaNoExiste);
    // Como en usuarios y contactos: para quien trabaja en una empresa suspendida, esa empresa no existe (404); admin-plataforma
    // la ve y recibe el 409 al querer cambiarla.
    let mut en_suspendida = asesor(1);
    en_suspendida.membresias[0].empresa = SUSPENDIDA;
    let e =
        m.c.crear(&en_suspendida, SUSPENDIDA, crear(TELEFONO))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorSeguimiento::EmpresaNoExiste);
    let e =
        m.c.crear(&admin_plataforma(), SUSPENDIDA, crear(TELEFONO))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorSeguimiento::EmpresaSuspendida);
    assert_eq!(m.contactos.cuantos(SUSPENDIDA), 0);
    assert!(m.almacen.anotaciones().is_empty());
}

// ---------------------------------------------------------------------------------------------------------------------
// Comandos: etapa, asesor, tarea, interacción

#[tokio::test]
async fn mover_de_etapa_es_libre_sube_la_version_y_anota_el_autor() {
    // Aceptación: 018-A9, 018-A10
    let m = mundo();
    let yo = asesor(1);
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    let a =
        m.c.mover_de_etapa(&yo, A, o, mover(1, "inscrito", None))
            .await
            .unwrap();
    assert_eq!((a.etapa, a.version), ("inscrito", Version(2)));
    // Hacia atrás también.
    let b =
        m.c.mover_de_etapa(&yo, A, o, mover(2, "nuevo", None))
            .await
            .unwrap();
    assert_eq!((b.etapa, b.version), ("nuevo", Version(3)));
    let anotadas: Vec<_> = m.almacen.anotaciones().into_iter().collect();
    assert_eq!(
        anotadas[1],
        ("cambiar_etapa", ActorTipo::Equipo, Some(persona(1)))
    );
    assert_eq!(anotadas.len(), 3);
}

#[tokio::test]
async fn una_version_vieja_es_conflicto_y_la_misma_etapa_no_cambia_nada() {
    // Aceptación: 018-A9
    let m = mundo();
    let yo = asesor(1);
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    m.c.mover_de_etapa(&yo, A, o, mover(1, "contactado", None))
        .await
        .unwrap();
    let e =
        m.c.mover_de_etapa(&yo, A, o, mover(1, "inscrito", None))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorSeguimiento::ConflictoVersion);
    let igual =
        m.c.mover_de_etapa(&yo, A, o, mover(2, "contactado", None))
            .await
            .unwrap();
    assert_eq!(
        (igual.etapa, igual.version),
        ("contactado", Version(2)),
        "lo mismo no sube la versión"
    );
    assert_eq!(m.almacen.anotaciones().len(), 2, "crear y un solo cambio");
}

#[tokio::test]
async fn perdido_exige_motivo_y_al_salir_de_perdido_el_motivo_se_borra() {
    // Aceptación: 018-A11, 018-A12
    let m = mundo();
    let yo = asesor(1);
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    let sin_motivo =
        m.c.mover_de_etapa(&yo, A, o, mover(1, "perdido", None))
            .await
            .unwrap_err();
    assert!(matches!(sin_motivo, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == "motivo_perdida"));
    let perdida =
        m.c.mover_de_etapa(&yo, A, o, mover(1, "perdido", Some("No le interesó")))
            .await
            .unwrap();
    assert_eq!(perdida.motivo_perdida.as_deref(), Some("No le interesó"));
    let abierta =
        m.c.mover_de_etapa(&yo, A, o, mover(2, "contactado", None))
            .await
            .unwrap();
    assert_eq!((abierta.etapa, abierta.motivo_perdida), ("contactado", None));
    for (etapa, motivo) in [
        ("ganado", None),
        ("nuevo", Some("x")),
        ("perdido", Some(&*"m".repeat(301))),
    ] {
        let e =
            m.c.mover_de_etapa(&yo, A, o, mover(3, etapa, motivo))
                .await
                .unwrap_err();
        assert!(matches!(e, ErrorSeguimiento::DatoInvalido(_)), "{etapa}: {e:?}");
    }
    assert_eq!(
        m.almacen.oportunidades(A)[0].version,
        Version(3),
        "lo inválido no tocó nada"
    );
}

#[tokio::test]
async fn un_asesor_solo_toca_lo_suyo_y_quien_ve_todo_toca_todo() {
    // Aceptación: 018-A7
    let m = mundo();
    let (ana, beto) = (asesor(1), asesor(2));
    let de_ana = oportunidad_de(&m, &ana, TELEFONO).await;
    let tarea = m.almacen.tareas_de(de_ana)[0].id;
    let ajeno = |e: Option<ErrorSeguimiento>| assert_eq!(e, Some(ErrorSeguimiento::NoExiste));
    ajeno(
        m.c.mover_de_etapa(&beto, A, de_ana, mover(1, "contactado", None))
            .await
            .err(),
    );
    ajeno(
        m.c.cambiar_asesor(
            &beto,
            A,
            de_ana,
            CambiarAsesor {
                version: Version(1),
                asesor_id: Some(persona(2)),
            },
        )
        .await
        .err(),
    );
    ajeno(m.c.marcar_tarea_hecha(&beto, A, tarea).await.err());
    ajeno(
        m.c.registrar_interaccion(&beto, A, nota(de_ana, "hola"))
            .await
            .err(),
    );
    // Lo suyo sí, y Gerencia toca lo de cualquiera.
    m.c.mover_de_etapa(&ana, A, de_ana, mover(1, "contactado", None))
        .await
        .unwrap();
    m.c.mover_de_etapa(&gerencia(), A, de_ana, mover(2, "inscrito", None))
        .await
        .unwrap();
    m.c.marcar_tarea_hecha(&gerencia(), A, tarea).await.unwrap();
    m.c.registrar_interaccion(&admin_plataforma(), A, nota(de_ana, "desde la plataforma"))
        .await
        .unwrap();
}

#[tokio::test]
async fn cambiar_el_asesor_exige_version_y_deja_la_oportunidad_sin_asesor_si_se_pide() {
    // Aceptación: 018-A13
    let m = mundo();
    let yo = gerencia();
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    let a =
        m.c.cambiar_asesor(
            &yo,
            A,
            o,
            CambiarAsesor {
                version: Version(1),
                asesor_id: Some(persona(5)),
            },
        )
        .await
        .unwrap();
    assert_eq!((a.asesor_id, a.version), (Some(persona(5)), Version(2)));
    let e =
        m.c.cambiar_asesor(
            &yo,
            A,
            o,
            CambiarAsesor {
                version: Version(1),
                asesor_id: None,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorSeguimiento::ConflictoVersion);
    let sin =
        m.c.cambiar_asesor(
            &yo,
            A,
            o,
            CambiarAsesor {
                version: Version(2),
                asesor_id: None,
            },
        )
        .await
        .unwrap();
    assert_eq!((sin.asesor_id, sin.version), (None, Version(3)));
    let igual =
        m.c.cambiar_asesor(
            &yo,
            A,
            o,
            CambiarAsesor {
                version: Version(3),
                asesor_id: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(igual.version, Version(3), "el mismo asesor no cambia nada");
}

#[tokio::test]
async fn marcar_una_tarea_hecha_suma_un_intento_y_repetirlo_no_cambia_la_hora() {
    // Aceptación: 018-A14
    let m = mundo();
    let yo = asesor(1);
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    let tareas = m.almacen.tareas_de(o);
    let a = m.c.marcar_tarea_hecha(&yo, A, tareas[0].id).await.unwrap();
    assert_eq!(
        (a.intentos, a.tarea.hecha_en, a.oportunidad_id),
        (1, Some(ahora()), o)
    );
    let otra = m.c.marcar_tarea_hecha(&yo, A, tareas[1].id).await.unwrap();
    assert_eq!(otra.intentos, 2);
    let repetida = m.c.marcar_tarea_hecha(&yo, A, tareas[0].id).await.unwrap();
    assert_eq!((repetida.intentos, repetida.tarea.hecha_en), (2, Some(ahora())));
    let e =
        m.c.marcar_tarea_hecha(&yo, A, TareaId::desde(Uuid::from_u128(999)))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorSeguimiento::NoExiste);
    let hechas = m
        .almacen
        .anotaciones()
        .into_iter()
        .filter(|(a, _, _)| *a == "hacer_tarea")
        .count();
    assert_eq!(hechas, 2, "repetir no anota nada");
}

#[tokio::test]
async fn la_primera_interaccion_de_una_persona_marca_la_atencion_y_las_siguientes_no() {
    // Aceptación: 018-A15
    let m = mundo();
    let yo = asesor(1);
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    let primera =
        m.c.registrar_interaccion(
            &yo,
            A,
            RegistrarInteraccion {
                oportunidad_id: o,
                tipo: "llamada".into(),
                texto: "  Contestó  ".into(),
            },
        )
        .await
        .unwrap();
    assert!(primera.marco_atencion);
    assert_eq!((primera.tipo, primera.texto.as_str()), ("llamada", "Contestó"));
    assert_eq!(m.almacen.oportunidades(A)[0].atendido_en, Some(ahora()));
    let segunda =
        m.c.registrar_interaccion(&yo, A, nota(o, "Quedó en confirmar"))
            .await
            .unwrap();
    assert!(!segunda.marco_atencion);
    let marcas: Vec<_> = m.almacen.interacciones().into_iter().map(|i| i.3).collect();
    assert_eq!(marcas, vec![true, false]);
}

#[tokio::test]
async fn una_nota_no_marca_la_atencion_y_la_llamada_que_sigue_si() {
    // Aceptación: 018-A15
    let m = mundo();
    let yo = asesor(1);
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    let primera =
        m.c.registrar_interaccion(&yo, A, nota(o, "Pidió fechas"))
            .await
            .unwrap();
    assert!(!primera.marco_atencion);
    assert_eq!(m.almacen.oportunidades(A)[0].atendido_en, None);
    let llamada = RegistrarInteraccion {
        oportunidad_id: o,
        tipo: "llamada".into(),
        texto: "Contestó".into(),
    };
    assert!(
        m.c.registrar_interaccion(&yo, A, llamada)
            .await
            .unwrap()
            .marco_atencion
    );
    assert_eq!(m.almacen.oportunidades(A)[0].atendido_en, Some(ahora()));
}

#[tokio::test]
async fn una_interaccion_con_tipo_o_texto_malo_no_llega_al_almacen() {
    // Aceptación: 018-A16
    let m = mundo();
    let yo = asesor(1);
    let o = oportunidad_de(&m, &yo, TELEFONO).await;
    let largo = "x".repeat(2001);
    for (tipo, texto, campo) in [
        ("sms", "hola", "tipo"),
        ("nota", "", "texto"),
        ("nota", "   ", "texto"),
        ("nota", largo.as_str(), "texto"),
        ("nota", "hola\u{0}", "texto"),
    ] {
        let d = RegistrarInteraccion {
            oportunidad_id: o,
            tipo: tipo.into(),
            texto: texto.into(),
        };
        let e = m.c.registrar_interaccion(&yo, A, d).await.unwrap_err();
        assert!(
            matches!(e, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == campo),
            "{tipo} {campo}: {e:?}"
        );
    }
    assert!(m.almacen.interacciones().is_empty());
    assert_eq!(m.almacen.oportunidades(A)[0].atendido_en, None);
}

#[tokio::test]
async fn la_interaccion_del_bot_queda_en_la_linea_de_tiempo_pero_no_marca_la_atencion() {
    // Aceptación: 018-A15
    let m = mundo();
    let o = oportunidad_de(&m, &asesor(1), TELEFONO).await;
    m.c.registrar_interaccion_del_bot(A, o, "Le envió fechas y precio")
        .await
        .unwrap();
    assert_eq!(
        m.almacen.oportunidades(A)[0].atendido_en,
        None,
        "el bot no cuenta"
    );
    assert_eq!(
        m.almacen.interacciones(),
        vec![(o, "bot", "Le envió fechas y precio".to_owned(), false)]
    );
    assert_eq!(
        m.almacen.anotaciones().last(),
        Some(&("registrar", ActorTipo::Sistema, None))
    );
    // Después una persona sí la marca.
    let escrita = RegistrarInteraccion {
        oportunidad_id: o,
        tipo: "whatsapp".into(),
        texto: "Le escribí".into(),
    };
    let p = m.c.registrar_interaccion(&asesor(1), A, escrita).await.unwrap();
    assert!(p.marco_atencion);
}

#[tokio::test]
async fn la_api_del_bot_rechaza_texto_malo_oportunidades_ajenas_y_empresas_suspendidas() {
    let m = mundo();
    let o = oportunidad_de(&m, &asesor(1), TELEFONO).await;
    assert_eq!(
        m.c.registrar_interaccion_del_bot(A, o, "  ").await,
        Err(ErrorInteraccionDelBot::TextoInvalido)
    );
    let otra = OportunidadId::desde(Uuid::from_u128(404));
    assert_eq!(
        m.c.registrar_interaccion_del_bot(A, otra, "hola").await,
        Err(ErrorInteraccionDelBot::NoExiste)
    );
    assert_eq!(
        m.c.registrar_interaccion_del_bot(B, o, "hola").await,
        Err(ErrorInteraccionDelBot::NoExiste),
        "es de A"
    );
    assert_eq!(
        m.c.registrar_interaccion_del_bot(NO_EXISTE, o, "hola").await,
        Err(ErrorInteraccionDelBot::EmpresaNoExiste)
    );
    assert_eq!(
        m.c.registrar_interaccion_del_bot(SUSPENDIDA, o, "hola").await,
        Err(ErrorInteraccionDelBot::EmpresaSuspendida)
    );
    assert!(m.almacen.interacciones().is_empty());
}

#[tokio::test]
async fn solo_se_asigna_un_asesor_con_la_membresia_activa() {
    // Aceptación: 018-A28
    let m = mundo();
    let gerencia = gerencia();
    let inactivo = persona(40);
    let con_inactivo = CrearOportunidad {
        asesor_id: Some(inactivo),
        ..crear(TELEFONO)
    };
    let e = m.c.crear(&gerencia, A, con_inactivo).await.unwrap_err();
    assert!(
        matches!(e, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == "asesor_id"),
        "{e:?}"
    );
    assert_eq!(
        m.contactos.cuantos(A),
        0,
        "un asesor inválido no deja ni el contacto"
    );
    let o = oportunidad_de(&m, &gerencia, TELEFONO).await;
    let pedido = CambiarAsesor {
        version: Version(1),
        asesor_id: Some(inactivo),
    };
    let e = m.c.cambiar_asesor(&gerencia, A, o, pedido).await.unwrap_err();
    assert!(
        matches!(e, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == "asesor_id"),
        "{e:?}"
    );
    // Una persona activa sí; y dejarla sin asesor no necesita comprobar a nadie.
    let ok = CambiarAsesor {
        version: Version(1),
        asesor_id: Some(persona(5)),
    };
    assert_eq!(
        m.c.cambiar_asesor(&gerencia, A, o, ok).await.unwrap().asesor_id,
        Some(persona(5))
    );
    let nadie = CambiarAsesor {
        version: Version(2),
        asesor_id: None,
    };
    assert_eq!(
        m.c.cambiar_asesor(&gerencia, A, o, nadie)
            .await
            .unwrap()
            .asesor_id,
        None
    );
}

#[tokio::test]
async fn quien_maneja_toma_una_oportunidad_sin_asesor_solo_para_si() {
    // Aceptación: 018-A28
    let m = mundo();
    let sin_asesor = CrearOportunidad {
        asesor_id: None,
        ..crear(TELEFONO)
    };
    // Admin-plataforma la crea sin asesor (no es de la empresa): nadie la tiene.
    let o =
        m.c.crear(&admin_plataforma(), A, sin_asesor)
            .await
            .unwrap()
            .oportunidad
            .id;
    let (ana, beto) = (asesor(1), asesor(2));
    let asignar = |version, a: u128| CambiarAsesor {
        version: Version(version),
        asesor_id: Some(persona(a)),
    };
    // No se la puede dar a otra persona ni tomarla para otra.
    assert_eq!(
        m.c.cambiar_asesor(&ana, A, o, asignar(1, 2)).await.unwrap_err(),
        ErrorSeguimiento::NoExiste
    );
    // La toma para sí.
    assert_eq!(
        m.c.cambiar_asesor(&ana, A, o, asignar(1, 1))
            .await
            .unwrap()
            .asesor_id,
        Some(persona(1))
    );
    // Ya tiene dueña: otro asesor sin ver_todo no se la quita ni se la pasa.
    assert_eq!(
        m.c.cambiar_asesor(&beto, A, o, asignar(2, 2)).await.unwrap_err(),
        ErrorSeguimiento::NoExiste
    );
    // Quien ve todo la reasigna.
    assert_eq!(
        m.c.cambiar_asesor(&gerencia(), A, o, asignar(2, 2))
            .await
            .unwrap()
            .asesor_id,
        Some(persona(2))
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Consultas

fn lead(n: u128, contacto: ContactoId) -> LeadVista {
    LeadVista {
        id: OportunidadId::desde(Uuid::from_u128(0x5000 + n)),
        contacto: ContactoVista::solo_id(contacto),
        marca_id: MARCA,
        asesor_id: Some(persona(1)),
        etapa: "nuevo",
        version: Version(1),
        origen: Some("landing"),
        ingreso: ahora(),
        atencion: AtencionVista::from(seguimiento_domain::Atencion::nueva(
            EstadoAtencion::SinAtender,
            20,
        )),
        proxima_tarea: None,
    }
}

/// Un contacto que existe en el doble de contactos, con nombre, y su id.
async fn contacto_con_nombre(m: &Mundo, telefono: &str, nombre: &str) -> ContactoId {
    use seguimiento_application::ports::outbound::ResolverContacto;
    let id = m
        .contactos
        .buscar_o_crear_por_telefono(A, telefono)
        .await
        .unwrap()
        .id;
    m.contactos.nombrar(A, telefono, nombre);
    id
}

#[tokio::test]
async fn la_bandeja_pide_el_alcance_correcto_y_completa_el_nombre_del_contacto() {
    // Aceptación: 018-A5, 018-A6
    let m = mundo();
    let rosa = contacto_con_nombre(&m, TELEFONO, "Rosa Quispe").await;
    let sin_nombre = ContactoId::desde(Uuid::from_u128(0xdead));
    m.almacen.cargar_bandeja(BandejaLeida {
        pestanas: PestanasVista {
            sin_atender: 2,
            hoy: 0,
            vencida: 0,
            todos: 2,
            sin_asignar: 0,
        },
        filas: vec![lead(1, rosa), lead(2, rosa), lead(3, sin_nombre)],
        hay_mas: true,
    });
    let filtro = FiltroBandeja {
        sin_asignar: false,
        marca: Some(MARCA),
        estado: Some("sin-atender".into()),
        limite: Limite::desde(Some(30)),
    };
    let b = m.q.bandeja(&asesor(1), A, filtro.clone()).await.unwrap();
    assert_eq!(b.datos[0].contacto.nombre.as_deref(), Some("Rosa Quispe"));
    assert_eq!(b.datos[1].contacto.nombre.as_deref(), Some("Rosa Quispe"));
    assert_eq!(
        b.datos[2].contacto,
        ContactoVista::solo_id(sin_nombre),
        "el que no está queda con su id"
    );
    assert!(b.hay_mas);
    assert_eq!(b.pestanas.todos, 2);
    let pedidos = m.contactos.pedidos_de_resumenes();
    assert_eq!(pedidos.len(), 1, "una sola lectura por página");
    assert_eq!(pedidos[0].len(), 2, "un contacto repetido se pide una vez");
    let c = m.almacen.criterios();
    assert_eq!(
        (c[0].marca, c[0].estado, c[0].limite.valor()),
        (Some(MARCA), Some(EstadoAtencion::SinAtender), 30)
    );
    m.q.bandeja(&gerencia(), A, filtro).await.unwrap();
    let alcances: Vec<_> = m.almacen.lecturas().into_iter().map(|l| l.alcance).collect();
    assert_eq!(alcances, vec![Alcance::PropioOLibre(persona(1)), Alcance::Todo]);
}

#[tokio::test]
async fn quien_maneja_ve_ademas_lo_que_no_tiene_asesor_y_quien_solo_ve_no() {
    // Aceptación: 018-A31
    let m = mundo();
    m.almacen.cargar_bandeja(BandejaLeida {
        pestanas: PestanasVista::default(),
        filas: vec![],
        hay_mas: false,
    });
    m.almacen.cargar_columnas(vec![]);
    let f = FiltroBandeja {
        sin_asignar: false,
        marca: None,
        estado: None,
        limite: Limite::desde(None),
    };
    let k = FiltroKanban {
        sin_asignar: true,
        marca: None,
        limite: Limite::desde(None),
    };
    let solo_ve = actor(3, &[Permiso::SeguimientoVer]);
    for quien in [&asesor(1), &solo_ve] {
        m.q.bandeja(quien, A, f.clone()).await.unwrap();
        m.q.kanban(quien, A, k).await.unwrap();
    }
    m.q.bandeja(&gerencia(), A, f).await.unwrap();
    let alcances: Vec<_> = m.almacen.lecturas().into_iter().map(|l| l.alcance).collect();
    assert_eq!(
        alcances,
        vec![
            Alcance::PropioOLibre(persona(1)),
            Alcance::PropioOLibre(persona(1)),
            Alcance::Propio(persona(3)),
            Alcance::Propio(persona(3)),
            Alcance::Todo,
        ]
    );
    assert!(m.almacen.criterios().iter().all(|c| !c.sin_asignar));
}

#[tokio::test]
async fn las_lecturas_cuentan_hoy_en_la_zona_de_la_empresa_y_sin_zona_en_la_de_por_defecto() {
    // Aceptación: 018-A29
    let m = mundo();
    m.almacen.cargar_bandeja(BandejaLeida {
        pestanas: PestanasVista::default(),
        filas: vec![],
        hay_mas: false,
    });
    m.almacen.cargar_indicadores(
        seguimiento_application::ResumenVista {
            sin_atender: 0,
            vencidas: 0,
            inscritos_semana: 0,
            minutos_primera_respuesta: 0,
            porcentaje_contactados: 0,
        },
        vec![],
    );
    let filtro = FiltroBandeja {
        sin_asignar: false,
        marca: None,
        estado: None,
        limite: Limite::desde(None),
    };
    m.q.bandeja(&asesor(1), A, filtro.clone()).await.unwrap();
    m.q.resumen(&asesor(1), A).await.unwrap();
    // La empresa B no tiene una zona propia: la de por defecto.
    let mut en_b = asesor(1);
    en_b.membresias[0].empresa = B;
    m.q.bandeja(&en_b, B, filtro).await.unwrap();
    let zonas: Vec<_> = m
        .almacen
        .lecturas()
        .into_iter()
        .map(|l| (l.que, l.zona))
        .collect();
    assert_eq!(
        zonas,
        vec![
            ("bandeja", "America/Bogota".to_owned()),
            ("resumen", "America/Bogota".to_owned()),
            ("bandeja", "America/Lima".to_owned())
        ]
    );
}

#[tokio::test]
async fn una_pestana_desconocida_es_un_dato_invalido_y_no_toca_la_base() {
    let m = mundo();
    for malo in ["todos", "SinAtender", "'; DROP TABLE x; --", ""] {
        let f = FiltroBandeja {
            sin_asignar: false,
            marca: None,
            estado: Some(malo.into()),
            limite: Limite::desde(None),
        };
        let e = m.q.bandeja(&asesor(1), A, f).await.unwrap_err();
        assert!(
            matches!(e, ErrorSeguimiento::DatoInvalido(ref d) if d.campo == "estado"),
            "{malo:?}: {e:?}"
        );
    }
    assert!(m.almacen.lecturas().is_empty());
}

#[tokio::test]
async fn cada_consulta_exige_seguimiento_ver_y_cada_persona_ve_lo_suyo() {
    // Aceptación: 018-A6, 018-A18
    let m = mundo();
    m.almacen.cargar_bandeja(BandejaLeida {
        pestanas: PestanasVista::default(),
        filas: vec![],
        hay_mas: false,
    });
    m.almacen.cargar_indicadores(
        seguimiento_application::ResumenVista {
            sin_atender: 0,
            vencidas: 0,
            inscritos_semana: 0,
            minutos_primera_respuesta: 0,
            porcentaje_contactados: 0,
        },
        vec![],
    );
    let id = OportunidadId::desde(Uuid::from_u128(1));
    let sin_ver = actor(2, &[Permiso::SeguimientoManejar]);
    let filtro = FiltroBandeja {
        sin_asignar: false,
        marca: None,
        estado: None,
        limite: Limite::desde(None),
    };
    let kanban = FiltroKanban {
        sin_asignar: false,
        marca: None,
        limite: Limite::desde(None),
    };
    let negadas = [
        m.q.bandeja(&sin_ver, A, filtro.clone()).await.err(),
        m.q.kanban(&sin_ver, A, kanban).await.err(),
        m.q.ficha(&sin_ver, A, id).await.err(),
        m.q.tareas_de_hoy(&sin_ver, A).await.err(),
        m.q.resumen(&sin_ver, A).await.err(),
        m.q.rendimiento(&sin_ver, A).await.err(),
    ];
    assert!(
        negadas.iter().all(|e| *e == Some(ErrorSeguimiento::SinPermiso)),
        "{negadas:?}"
    );
    assert_eq!(
        m.q.bandeja(&asesor(1), B, filtro.clone()).await.unwrap_err(),
        ErrorSeguimiento::EmpresaNoExiste
    );
    // Una empresa suspendida se puede leer (admin-plataforma); para quien trabaja en ella, no existe.
    let mut en_suspendida = asesor(1);
    en_suspendida.membresias[0].empresa = SUSPENDIDA;
    assert_eq!(
        m.q.bandeja(&en_suspendida, SUSPENDIDA, filtro.clone())
            .await
            .unwrap_err(),
        ErrorSeguimiento::EmpresaNoExiste
    );
    assert!(m.q.bandeja(&admin_plataforma(), SUSPENDIDA, filtro).await.is_ok());
    // Cada una de las lecturas de arriba con ver: alcance propio; con ver_todo y como admin-plataforma, todo.
    for actor in [asesor(1), gerencia(), admin_plataforma()] {
        m.q.resumen(&actor, A).await.unwrap();
        m.q.rendimiento(&actor, A).await.unwrap();
    }
    let alcances: Vec<_> = m
        .almacen
        .lecturas()
        .into_iter()
        .filter(|l| l.que == "resumen")
        .map(|l| l.alcance)
        .collect();
    assert_eq!(
        alcances,
        vec![Alcance::Propio(persona(1)), Alcance::Todo, Alcance::Todo]
    );
}

#[tokio::test]
async fn el_rendimiento_lista_a_todo_el_equipo_aunque_no_tenga_oportunidades() {
    // Aceptación: 018-A30
    let m = mundo();
    let con_filas = seguimiento_application::RendimientoVista {
        asesor_id: persona(2),
        nombre: None,
        asignados: 3,
        contactados: 2,
        inscritos: 1,
        vencidas: 1,
    };
    // Ana (persona 40, que ya no está en el equipo) todavía tiene una oportunidad: sale, sin nombre.
    let ya_no_esta = seguimiento_application::RendimientoVista {
        asesor_id: persona(40),
        nombre: None,
        asignados: 1,
        ..con_filas.clone()
    };
    m.almacen.cargar_indicadores(
        seguimiento_application::ResumenVista {
            sin_atender: 0,
            vencidas: 0,
            inscritos_semana: 0,
            minutos_primera_respuesta: 0,
            porcentaje_contactados: 0,
        },
        vec![con_filas.clone(), ya_no_esta],
    );
    // Quien ve todo recibe a las nueve personas del equipo: la de las tres filas con sus números, las demás en cero y con nombre.
    let todos = m.q.rendimiento(&gerencia(), A).await.unwrap();
    assert_eq!(todos.len(), 10, "las 9 del equipo y la que ya no está");
    let de = |id: u128| todos.iter().find(|r| r.asesor_id == persona(id)).unwrap();
    assert_eq!((de(2).asignados, de(2).nombre.is_some()), (3, true));
    assert_eq!(
        (de(5).asignados, de(5).vencidas, de(5).nombre.is_some()),
        (0, 0, true)
    );
    assert_eq!((de(40).asignados, de(40).nombre.clone()), (1, None));
    // Quien ve lo suyo recibe de más, del equipo, solo su propia fila (con ceros si no tiene oportunidades), nunca la de otra persona
    // que tampoco tiene oportunidades. (Las filas con oportunidades ya las limita el almacén real a su alcance.)
    let suyo = m.q.rendimiento(&asesor(5), A).await.unwrap();
    let ids: Vec<_> = suyo.iter().map(|r| r.asesor_id).collect();
    assert!(ids.contains(&persona(5)) && !ids.contains(&persona(3)), "{ids:?}");
    assert_eq!(
        suyo.iter().find(|r| r.asesor_id == persona(5)).unwrap().asignados,
        0
    );
}

#[tokio::test]
async fn el_kanban_completa_los_contactos_de_todas_las_columnas() {
    // Aceptación: 018-A6
    let m = mundo();
    let ana = contacto_con_nombre(&m, TELEFONO, "Ana").await;
    let beto = contacto_con_nombre(&m, "+51911111111", "Beto").await;
    m.almacen.cargar_columnas(vec![
        seguimiento_application::ColumnaVista {
            etapa: "nuevo",
            total: 1,
            oportunidades: vec![lead(1, ana)],
        },
        seguimiento_application::ColumnaVista {
            etapa: "cliente",
            total: 1,
            oportunidades: vec![lead(2, beto)],
        },
    ]);
    let k =
        m.q.kanban(
            &asesor(1),
            A,
            FiltroKanban {
                sin_asignar: false,
                marca: None,
                limite: Limite::desde(None),
            },
        )
        .await
        .unwrap();
    let nombres: Vec<_> = k
        .iter()
        .flat_map(|c| &c.oportunidades)
        .map(|l| l.contacto.nombre.clone().unwrap())
        .collect();
    assert_eq!(nombres, vec!["Ana", "Beto"]);
    assert_eq!(m.contactos.pedidos_de_resumenes().len(), 1);
    assert_eq!(
        m.almacen.lecturas(),
        vec![Lectura {
            que: "kanban",
            alcance: Alcance::PropioOLibre(persona(1)),
            marcas: MarcasVisibles::Todas,
            zona: "America/Bogota".to_owned()
        }]
    );
}

fn tarea_leida(n: u128, dia: u8, vence: OffsetDateTime, hecha: Option<OffsetDateTime>) -> TareaLeida {
    TareaLeida {
        id: TareaId::desde(Uuid::from_u128(0x6000 + n)),
        paso_cadencia: Some(dia),
        canal: CanalTarea::Whatsapp,
        texto: format!("Paso {dia}"),
        vence_en: vence,
        hecha_en: hecha,
        cancelada_en: None,
    }
}

fn ficha_leida(etapa: Etapa, atendido: bool, tareas: Vec<TareaLeida>) -> FichaLeida {
    FichaLeida {
        id: OportunidadId::desde(Uuid::from_u128(0x5001)),
        contacto: ContactoVista::solo_id(ContactoId::desde(Uuid::from_u128(0xc001))),
        marca_id: MARCA,
        asesor_id: Some(persona(1)),
        etapa,
        motivo_perdida: (etapa == Etapa::Perdido).then(|| "Caro".to_owned()),
        origen: Some(Origen::Landing),
        ingreso: ahora() - Duration::days(2),
        atendido_en: atendido.then(|| ahora() - Duration::days(2) + Duration::minutes(6)),
        version: Version(4),
        tareas,
        linea_de_tiempo: vec![
            EntradaLeida {
                fecha: ahora() - Duration::hours(1),
                tipo_o_etapa: "contactado",
                es_interaccion: false,
                texto: None,
                de_bot: false,
                autor_id: Some(persona(1)),
            },
            EntradaLeida {
                fecha: ahora() - Duration::days(1),
                tipo_o_etapa: "nota",
                es_interaccion: true,
                texto: Some("Pidió fechas".into()),
                de_bot: true,
                autor_id: None,
            },
        ],
        hoy: VentanaDelDia {
            desde: ahora() - Duration::hours(10),
            hasta: ahora() + Duration::hours(14),
        },
    }
}

#[tokio::test]
async fn la_ficha_arma_la_atencion_el_embudo_la_cadencia_y_la_linea_de_tiempo() {
    // Aceptación: 018-A8
    let m = mundo();
    let ingreso = ahora() - Duration::days(2);
    let tareas = vec![
        tarea_leida(1, 0, ingreso, Some(ingreso + Duration::minutes(6))),
        tarea_leida(2, 1, ingreso + Duration::days(1), None),
        tarea_leida(3, 3, ingreso + Duration::days(3), None),
        tarea_leida(4, 7, ingreso + Duration::days(7), None),
    ];
    let f = ficha_leida(Etapa::Contactado, true, tareas);
    let id = f.id;
    m.almacen.cargar_ficha(f);
    let v = m.q.ficha(&asesor(1), A, id).await.unwrap();
    assert_eq!((v.etapa, v.intentos, v.version), ("contactado", 1, Version(4)));
    let estados: Vec<_> = v.cadencia.iter().map(|p| (p.dia, p.estado)).collect();
    assert_eq!(
        estados,
        vec![(0, "hecho"), (1, "vencido"), (3, "pendiente"), (7, "pendiente")]
    );
    // La próxima tarea pendiente venció hace un día: la oportunidad está vencida y en alerta.
    assert_eq!((v.atencion.estado, v.atencion.en_alerta), ("vencida", true));
    assert_eq!(v.atencion.minutos_espera, 24 * 60);
    assert_eq!(
        v.embudo.camino,
        ["nuevo", "contactado", "inscrito", "asistio", "cliente"]
    );
    assert_eq!((v.embudo.etapa, v.embudo.perdida), ("contactado", false));
    assert_eq!(v.origen, Some("landing"));
    let entradas: Vec<_> = v
        .linea_de_tiempo
        .iter()
        .map(|e| (e.clase, e.tipo, e.etapa, e.autor_tipo))
        .collect();
    assert_eq!(
        entradas,
        vec![
            ("etapa", None, Some("contactado"), "equipo"),
            ("interaccion", Some("nota"), None, "bot")
        ]
    );
}

#[tokio::test]
async fn en_una_oportunidad_cerrada_ningun_paso_se_vence_y_esta_al_dia() {
    // Aceptación: 018-A4, 018-A8
    let m = mundo();
    let ingreso = ahora() - Duration::days(30);
    let f = ficha_leida(
        Etapa::Perdido,
        false,
        vec![
            tarea_leida(1, 0, ingreso, None),
            tarea_leida(2, 1, ingreso + Duration::days(1), None),
        ],
    );
    let id = f.id;
    m.almacen.cargar_ficha(f);
    let v = m.q.ficha(&gerencia(), A, id).await.unwrap();
    assert_eq!(v.atencion.estado, "al-dia");
    assert!(v.cadencia.iter().all(|p| p.estado == "pendiente"));
    assert!(v.embudo.perdida);
    assert_eq!(v.motivo_perdida.as_deref(), Some("Caro"));
}

#[tokio::test]
async fn una_ficha_que_no_existe_o_no_se_ve_es_404() {
    // Aceptación: 018-A7
    let m = mundo();
    let f = ficha_leida(Etapa::Nuevo, false, vec![]);
    m.almacen.cargar_ficha(f);
    let otra = OportunidadId::desde(Uuid::from_u128(1));
    assert_eq!(
        m.q.ficha(&asesor(1), A, otra).await.unwrap_err(),
        ErrorSeguimiento::NoExiste
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Filtro por marca (spec 028)

const MARCA_B: MarcaId = MarcaId::desde(Uuid::from_u128(0x88));

/// Crea, como Gerencia (ve todas), una oportunidad de esa marca para ese asesor y devuelve su id.
async fn oportunidad_en(m: &Mundo, marca: MarcaId, telefono: &str, asesor_id: u128) -> OportunidadId {
    let d = CrearOportunidad {
        marca_id: marca,
        asesor_id: Some(persona(asesor_id)),
        ..crear(telefono)
    };
    m.c.crear(&gerencia(), A, d).await.unwrap().oportunidad.id
}

#[tokio::test]
async fn las_lecturas_piden_al_almacen_solo_las_marcas_que_ve_la_persona() {
    // Aceptación: 028-R3, 028-R5
    let m = mundo();
    m.marcas.ve_solo(persona(1), &[MARCA]);
    m.almacen.cargar_bandeja(BandejaLeida {
        pestanas: PestanasVista::default(),
        filas: vec![],
        hay_mas: false,
    });
    m.almacen.cargar_indicadores(
        seguimiento_application::ResumenVista {
            sin_atender: 0,
            vencidas: 0,
            inscritos_semana: 0,
            minutos_primera_respuesta: 0,
            porcentaje_contactados: 0,
        },
        vec![],
    );
    let filtro = FiltroBandeja {
        sin_asignar: false,
        marca: None,
        estado: None,
        limite: Limite::desde(None),
    };
    let kanban = FiltroKanban {
        sin_asignar: false,
        marca: None,
        limite: Limite::desde(None),
    };
    let yo = asesor(1);
    m.q.bandeja(&yo, A, filtro.clone()).await.unwrap();
    m.q.kanban(&yo, A, kanban).await.unwrap();
    m.q.ficha(&yo, A, OportunidadId::desde(Uuid::from_u128(1)))
        .await
        .unwrap_err();
    m.q.tareas_de_hoy(&yo, A).await.unwrap();
    m.q.resumen(&yo, A).await.unwrap();
    m.q.rendimiento(&yo, A).await.unwrap();
    let pedidas: Vec<_> = m
        .almacen
        .lecturas()
        .into_iter()
        .map(|l| (l.que, l.marcas))
        .collect();
    let solo = MarcasVisibles::Solo(vec![MARCA]);
    assert_eq!(
        pedidas,
        [
            "bandeja",
            "kanban",
            "ficha",
            "tareas_de_hoy",
            "resumen",
            "rendimiento"
        ]
        .map(|q| (q, solo.clone()))
        .to_vec()
    );
    // Quien no tiene marcas asignadas (Gerencia) las ve todas, y el admin-plataforma también, sin preguntar.
    let antes = m.marcas.preguntas();
    m.q.bandeja(&gerencia(), A, filtro.clone()).await.unwrap();
    m.q.bandeja(&admin_plataforma(), A, filtro).await.unwrap();
    let ultimas: Vec<_> = m
        .almacen
        .lecturas()
        .into_iter()
        .rev()
        .take(2)
        .map(|l| l.marcas)
        .collect();
    assert_eq!(ultimas, vec![MarcasVisibles::Todas, MarcasVisibles::Todas]);
    assert_eq!(m.marcas.preguntas(), antes + 1, "solo la persona se pregunta");
}

#[tokio::test]
async fn sin_el_permiso_de_ver_o_si_fallan_las_marcas_no_se_lee_nada() {
    // Aceptación: 028-R5
    // Seguridad: si no se pueden leer las marcas no se devuelve nada (se niega por defecto, no se ve todo)
    let m = mundo();
    let filtro = FiltroBandeja {
        sin_asignar: false,
        marca: None,
        estado: None,
        limite: Limite::desde(None),
    };
    let sin_ver = actor(2, &[Permiso::SeguimientoManejar]);
    assert_eq!(
        m.q.bandeja(&sin_ver, A, filtro.clone()).await.unwrap_err(),
        ErrorSeguimiento::SinPermiso
    );
    assert_eq!(m.marcas.preguntas(), 0);
    m.marcas.caer();
    let e = m.q.bandeja(&asesor(1), A, filtro).await.unwrap_err();
    assert!(matches!(e, ErrorSeguimiento::Almacen(_)), "{e:?}");
    assert!(m.almacen.lecturas().is_empty());
}

#[tokio::test]
async fn los_comandos_sobre_una_oportunidad_de_otra_marca_dan_404_y_no_cambian_nada() {
    // Aceptación: 028-R4, 028-A8
    // Seguridad: quien solo tiene la marca A no mueve, no reasigna, no marca tareas ni anota en una oportunidad de la B
    let m = mundo();
    m.marcas.ve_solo(persona(1), &[MARCA]);
    let de_a = oportunidad_en(&m, MARCA, "+51987000001", 1).await;
    let de_b = oportunidad_en(&m, MARCA_B, "+51987000002", 1).await;
    let tarea_b = m.almacen.tareas_de(de_b)[0].id;
    let antes = (m.almacen.oportunidades(A), m.almacen.anotaciones().len());
    let yo = asesor(1);
    let no_existe = ErrorSeguimiento::NoExiste;
    assert_eq!(
        m.c.mover_de_etapa(&yo, A, de_b, mover(1, "contactado", None))
            .await
            .unwrap_err(),
        no_existe
    );
    let asesor_nuevo = CambiarAsesor {
        version: Version(1),
        asesor_id: Some(persona(2)),
    };
    assert_eq!(
        m.c.cambiar_asesor(&yo, A, de_b, asesor_nuevo).await.unwrap_err(),
        no_existe
    );
    assert_eq!(
        m.c.marcar_tarea_hecha(&yo, A, tarea_b).await.unwrap_err(),
        no_existe
    );
    assert_eq!(
        m.c.registrar_interaccion(&yo, A, nota(de_b, "hola"))
            .await
            .unwrap_err(),
        no_existe
    );
    assert_eq!((m.almacen.oportunidades(A), m.almacen.anotaciones().len()), antes);
    assert!(m.almacen.interacciones().is_empty());
    assert!(m.almacen.tareas_de(de_b).iter().all(|t| t.hecha_en.is_none()));
    // Con su marca, sí; y Gerencia (todas) toca la de la B.
    assert!(
        m.c.mover_de_etapa(&yo, A, de_a, mover(1, "contactado", None))
            .await
            .is_ok()
    );
    assert!(
        m.c.mover_de_etapa(&gerencia(), A, de_b, mover(1, "contactado", None))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn crear_en_una_marca_que_no_se_ve_da_404_y_no_crea_ni_el_contacto() {
    // Aceptación: 028-R4, 028-A9
    // Seguridad: quien solo tiene la marca A no abre oportunidades en la B
    let m = mundo();
    m.marcas.ve_solo(persona(1), &[MARCA]);
    let en_b = CrearOportunidad {
        marca_id: MARCA_B,
        ..crear(TELEFONO)
    };
    assert_eq!(
        m.c.crear(&asesor(1), A, en_b).await.unwrap_err(),
        ErrorSeguimiento::NoExiste
    );
    assert_eq!(m.contactos.cuantos(A), 0, "ni el contacto");
    assert!(m.almacen.oportunidades(A).is_empty() && m.almacen.anotaciones().is_empty());
    // En su marca, sí; y quien ve todas, en cualquiera.
    assert!(m.c.crear(&asesor(1), A, crear(TELEFONO)).await.is_ok());
    let en_b = CrearOportunidad {
        marca_id: MARCA_B,
        ..crear("+51987000009")
    };
    assert!(m.c.crear(&gerencia(), A, en_b).await.is_ok());
}

#[tokio::test]
async fn la_interaccion_del_bot_no_depende_de_las_marcas_de_las_personas() {
    // Aceptación: 028-R6
    let m = mundo();
    m.marcas.ve_solo(persona(1), &[MARCA]);
    let de_b = oportunidad_en(&m, MARCA_B, "+51987000003", 1).await;
    let antes = m.marcas.preguntas();
    m.c.registrar_interaccion_del_bot(A, de_b, "El bot habló con ella")
        .await
        .unwrap();
    assert_eq!(m.almacen.interacciones().len(), 1);
    assert_eq!(m.marcas.preguntas(), antes, "el bot no pregunta por marcas");
}
