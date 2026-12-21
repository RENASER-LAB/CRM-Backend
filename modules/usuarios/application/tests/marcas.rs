//! Pruebas de los casos de uso de las marcas de una persona (spec 019) con dobles en memoria: asignar (reemplaza el
//! conjunto, idempotente), ver y la consulta pública `marcas_visibles`. Cada regla con su camino que debe fallar.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{Almacen, Empresas, Marcas};
use kernel::{Actor, Autor, EmpresaId, MarcaId, MarcasVisibles, Membresia, Permiso, RolId, UsuarioId};
use usuarios_api::{AsegurarRolesBase, ConsultaPersonas};
use usuarios_application::ports::outbound::EstadoEmpresa;
use usuarios_application::{
    AgregarPersona, ComandosMarcasDePersona, ComandosUsuarios, ConsultasUsuarios, ErrorUsuarios,
    ServicioComandosMarcasDePersona, ServicioComandosUsuarios, ServicioConsultasUsuarios,
};
use usuarios_domain::{MAX_MARCAS_POR_PERSONA, ROLES_BASE, permisos_iniciales};
use uuid::Uuid;

const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xb));
const SUSPENDIDA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xc));
/// Las marcas activas de A, la activa de B y una de A que ya no está activa (archivada).
const M1: MarcaId = MarcaId::desde(Uuid::from_u128(0x101));
const M2: MarcaId = MarcaId::desde(Uuid::from_u128(0x102));
const DE_B: MarcaId = MarcaId::desde(Uuid::from_u128(0x201));
const ARCHIVADA: MarcaId = MarcaId::desde(Uuid::from_u128(0x103));

type Asignar = ServicioComandosMarcasDePersona<Almacen, Empresas, Marcas>;

/// Los servicios sobre el mismo almacén: personas (para tener a quién asignar), asignar marcas y las consultas.
struct Servicio {
    almacen: Almacen,
    personas: ServicioComandosUsuarios<Almacen, Empresas>,
    asignar: Asignar,
    /// Las marcas activas de cada empresa, para archivar una a mitad de la prueba.
    marcas: Marcas,
    q: ServicioConsultasUsuarios<Almacen, Empresas, Marcas>,
}

/// El administrador de la plataforma: puede todo.
fn admin_plataforma() -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    }
}

/// Una persona de la empresa con el rol dado y los permisos iniciales de ese rol base.
fn de(empresa: EmpresaId, rol: &str) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(0x900))),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: rol.into(),
            permisos: permisos_iniciales(rol),
            marcas: None,
            activa: true,
        }],
    }
}

/// Los servicios con las empresas A, B y la suspendida, con sus roles base y sus marcas activas.
async fn servicio() -> Servicio {
    let empresas = Empresas::con(&[
        (A, EstadoEmpresa::Activa),
        (B, EstadoEmpresa::Activa),
        (SUSPENDIDA, EstadoEmpresa::Suspendida),
    ]);
    let almacen = Almacen::default();
    // La archivada no está entre las activas: así responde `ConsultaMarcas::marcas_activas`.
    let marcas = Marcas::con(&[(A, &[M1, M2]), (B, &[DE_B])]);
    let s = Servicio {
        almacen: almacen.clone(),
        personas: ServicioComandosUsuarios::nuevo(almacen.clone(), empresas.clone()),
        asignar: ServicioComandosMarcasDePersona::nuevo(almacen.clone(), empresas.clone(), marcas.clone()),
        q: ServicioConsultasUsuarios::nuevo(almacen, empresas).con_marcas(marcas.clone()),
        marcas,
    };
    for e in [A, B, SUSPENDIDA] {
        s.personas.asegurar_roles_base(e).await.unwrap();
    }
    s
}

/// Agrega una persona con ese rol base y devuelve su id.
async fn agregar(s: &Servicio, empresa: EmpresaId, correo: &str, rol: &str) -> UsuarioId {
    let roles = s.q.roles(&admin_plataforma(), empresa).await.unwrap();
    let rol_id: RolId = roles.iter().find(|r| r.nombre == rol).unwrap().id;
    s.personas
        .agregar(
            &admin_plataforma(),
            empresa,
            AgregarPersona {
                correo: correo.into(),
                nombre: "Rosa Quispe".into(),
                rol_id,
            },
        )
        .await
        .unwrap()
        .usuario_id
}

/// Las acciones anotadas por asignar marcas, con su persona y su autor.
fn asignaciones(s: &Servicio) -> Vec<(Uuid, Autor)> {
    s.almacen
        .anotadas()
        .into_iter()
        .filter(|(accion, _, _)| *accion == "asignar_marcas")
        .map(|(_, persona, autor)| (persona, autor))
        .collect()
}

// Aceptación: 019-R1
// Aceptación: 019-R2
#[tokio::test]
async fn el_administrador_asigna_marcas_y_la_persona_de_marketing_solo_ve_esas() {
    let s = servicio().await;
    let marketing = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    let admin = de(A, "Administrador");
    assert_eq!(
        s.q.marcas_visibles(A, marketing).await.unwrap(),
        MarcasVisibles::Todas
    );
    assert_eq!(s.q.ver_marcas(&admin, A, marketing).await, Ok(vec![]));
    let quedaron = s
        .asignar
        .asignar_marcas(&admin, A, marketing, vec![M2])
        .await
        .unwrap();
    assert_eq!(quedaron, vec![M2]);
    assert_eq!(s.q.ver_marcas(&admin, A, marketing).await, Ok(vec![M2]));
    assert_eq!(
        s.q.marcas_visibles(A, marketing).await.unwrap(),
        MarcasVisibles::Solo(vec![M2])
    );
}

// Aceptación: 019-R2
#[tokio::test]
async fn gerencia_y_el_administrador_ven_todas_aunque_les_asignen_marcas() {
    let s = servicio().await;
    let gerencia = agregar(&s, A, "gerente@renaser.pe", "Gerencia").await;
    let jefe = agregar(&s, A, "jefe@renaser.pe", "Administrador").await;
    for persona in [gerencia, jefe] {
        s.asignar
            .asignar_marcas(&admin_plataforma(), A, persona, vec![M1])
            .await
            .unwrap();
        assert_eq!(
            s.q.marcas_visibles(A, persona).await.unwrap(),
            MarcasVisibles::Todas
        );
    }
}

// Aceptación: 019-R2
#[tokio::test]
async fn los_cinco_roles_base_sin_marcas_asignadas_ven_todas_y_con_ellas_solo_tres_se_restringen() {
    let s = servicio().await;
    for (i, rol) in ROLES_BASE.into_iter().enumerate() {
        let persona = agregar(&s, A, &format!("p{i}@renaser.pe"), rol).await;
        assert_eq!(
            s.q.marcas_visibles(A, persona).await.unwrap(),
            MarcasVisibles::Todas,
            "{rol}"
        );
        s.asignar
            .asignar_marcas(&admin_plataforma(), A, persona, vec![M1])
            .await
            .unwrap();
        let con_marcas = s.q.marcas_visibles(A, persona).await.unwrap();
        let se_restringe = !["Administrador", "Gerencia"].contains(&rol);
        let esperado = if se_restringe {
            MarcasVisibles::Solo(vec![M1])
        } else {
            MarcasVisibles::Todas
        };
        assert_eq!(con_marcas, esperado, "{rol}");
    }
}

// Aceptación: 019-R1
#[tokio::test]
async fn asignar_reemplaza_el_conjunto_y_dejarlo_vacio_quita_la_restriccion() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    let admin = de(A, "Administrador");
    s.asignar
        .asignar_marcas(&admin, A, persona, vec![M1, M2])
        .await
        .unwrap();
    assert_eq!(s.q.ver_marcas(&admin, A, persona).await, Ok(vec![M1, M2]));
    s.asignar
        .asignar_marcas(&admin, A, persona, vec![M2])
        .await
        .unwrap();
    assert_eq!(s.q.ver_marcas(&admin, A, persona).await, Ok(vec![M2]));
    s.asignar
        .asignar_marcas(&admin, A, persona, vec![])
        .await
        .unwrap();
    assert_eq!(s.q.ver_marcas(&admin, A, persona).await, Ok(vec![]));
    assert_eq!(
        s.q.marcas_visibles(A, persona).await.unwrap(),
        MarcasVisibles::Todas
    );
    assert_eq!(asignaciones(&s).len(), 3, "cada cambio se anota");
}

// Aceptación: 019-R1
#[tokio::test]
async fn repetir_el_mismo_conjunto_es_idempotente_y_no_anota_otra_vez() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    let admin = de(A, "Administrador");
    // Con repetidas y en otro orden es el mismo conjunto: sale ordenado y sin repetir.
    let primera = s
        .asignar
        .asignar_marcas(&admin, A, persona, vec![M2, M1, M2])
        .await
        .unwrap();
    let segunda = s
        .asignar
        .asignar_marcas(&admin, A, persona, vec![M1, M2])
        .await
        .unwrap();
    assert_eq!((primera, segunda), (vec![M1, M2], vec![M1, M2]));
    assert_eq!(asignaciones(&s).len(), 1);
    // Vaciar lo que ya está vacío tampoco anota.
    let otra = agregar(&s, A, "luis@renaser.pe", "Marketing").await;
    s.asignar.asignar_marcas(&admin, A, otra, vec![]).await.unwrap();
    assert_eq!(asignaciones(&s).len(), 1);
}

// Aceptación: 019-R1
#[tokio::test]
async fn la_asignacion_se_anota_con_el_autor_y_sobre_la_persona() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    let admin = de(A, "Administrador");
    s.asignar
        .asignar_marcas(&admin, A, persona, vec![M1])
        .await
        .unwrap();
    assert_eq!(asignaciones(&s), vec![(persona.valor(), Autor::equipo(&admin))]);
}

// Aceptación: 019-R1
#[tokio::test]
async fn una_marca_de_otra_empresa_archivada_o_pasada_del_tope_es_422_y_no_deja_nada() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    let admin = de(A, "Administrador");
    for (marcas, motivo) in [
        (vec![M1, DE_B], "de otra empresa"),
        (vec![ARCHIVADA], "archivada"),
        (vec![MarcaId::desde(Uuid::from_u128(0x999))], "que no existe"),
    ] {
        let e = s
            .asignar
            .asignar_marcas(&admin, A, persona, marcas)
            .await
            .unwrap_err();
        assert!(
            matches!(&e, ErrorUsuarios::DatoInvalido(d) if d.campo == "marcas"),
            "{motivo}: {e:?}"
        );
    }
    let demasiadas: Vec<MarcaId> = (0..=MAX_MARCAS_POR_PERSONA as u128)
        .map(|i| MarcaId::desde(Uuid::from_u128(0x1000 + i)))
        .collect();
    let e = s
        .asignar
        .asignar_marcas(&admin, A, persona, demasiadas)
        .await
        .unwrap_err();
    assert!(matches!(&e, ErrorUsuarios::DatoInvalido(d) if d.campo == "marcas"));
    assert_eq!(s.q.ver_marcas(&admin, A, persona).await, Ok(vec![]));
    assert!(asignaciones(&s).is_empty());
}

// Seguridad: asignar y ver marcas piden marcas:manejar, no el nombre del rol (019-R1).
// Aceptación: 019-R1
#[tokio::test]
async fn sin_marcas_manejar_no_se_asigna_ni_se_ve_y_no_queda_nada_anotado() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    // Gerencia nace sin marcas:manejar: solo el Administrador lo tiene.
    let gerencia = de(A, "Gerencia");
    assert_eq!(
        s.asignar.asignar_marcas(&gerencia, A, persona, vec![M1]).await,
        Err(ErrorUsuarios::SinPermiso)
    );
    assert_eq!(
        s.q.ver_marcas(&gerencia, A, persona).await,
        Err(ErrorUsuarios::SinPermiso)
    );
    assert!(asignaciones(&s).is_empty());
    // El permiso, no el rol: Gerencia con marcas:manejar sí puede y un «Administrador» sin él no.
    let con_permiso = Actor {
        membresias: vec![Membresia {
            empresa: A,
            rol: "Gerencia".into(),
            permisos: vec![Permiso::MarcasManejar],
            marcas: None,
            activa: true,
        }],
        ..gerencia.clone()
    };
    assert!(
        s.asignar
            .asignar_marcas(&con_permiso, A, persona, vec![M1])
            .await
            .is_ok()
    );
    let sin_permiso = Actor {
        membresias: vec![Membresia {
            empresa: A,
            rol: "Administrador".into(),
            permisos: vec![],
            marcas: None,
            activa: true,
        }],
        ..gerencia
    };
    assert_eq!(
        s.asignar.asignar_marcas(&sin_permiso, A, persona, vec![M2]).await,
        Err(ErrorUsuarios::SinPermiso)
    );
}

// Seguridad: lo ajeno se ve como 404 (019-R3).
// Aceptación: 019-R3
#[tokio::test]
async fn lo_de_otra_empresa_no_existe_y_la_persona_ajena_tampoco() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    // El administrador de B no ve la empresa A: 404, y no se entera de si existe la persona.
    let admin_de_b = de(B, "Administrador");
    assert_eq!(
        s.asignar.asignar_marcas(&admin_de_b, A, persona, vec![M1]).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
    assert_eq!(
        s.q.ver_marcas(&admin_de_b, A, persona).await,
        Err(ErrorUsuarios::EmpresaNoExiste)
    );
    // Una persona de A no es de B: dentro de B, no existe (también para su propio administrador).
    assert_eq!(
        s.asignar
            .asignar_marcas(&admin_de_b, B, persona, vec![DE_B])
            .await,
        Err(ErrorUsuarios::NoExiste)
    );
    assert_eq!(
        s.q.ver_marcas(&admin_de_b, B, persona).await,
        Err(ErrorUsuarios::NoExiste)
    );
    // Y a quien no es de la empresa, la consulta pública no le da ninguna marca (se niega por defecto).
    assert_eq!(
        s.q.marcas_visibles(B, persona).await.unwrap(),
        MarcasVisibles::Solo(vec![])
    );
    assert!(asignaciones(&s).is_empty());
}

// Seguridad: asignar en una empresa no cambia lo que se ve en otra (019-R3).
// Aceptación: 019-R3
#[tokio::test]
async fn las_marcas_de_una_empresa_no_se_filtran_a_la_otra() {
    let s = servicio().await;
    let en_a = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    let en_b = agregar(&s, B, "ana@renaser.pe", "Marketing").await;
    assert_eq!(en_a, en_b, "la misma persona trabaja en las dos");
    s.asignar
        .asignar_marcas(&de(A, "Administrador"), A, en_a, vec![M1])
        .await
        .unwrap();
    assert_eq!(
        s.q.marcas_visibles(A, en_a).await.unwrap(),
        MarcasVisibles::Solo(vec![M1])
    );
    assert_eq!(s.q.marcas_visibles(B, en_b).await.unwrap(), MarcasVisibles::Todas);
    assert_eq!(s.q.ver_marcas(&de(B, "Administrador"), B, en_b).await, Ok(vec![]));
}

#[tokio::test]
async fn una_empresa_suspendida_no_admite_asignar_ni_siquiera_al_admin_plataforma() {
    let s = servicio().await;
    let persona = UsuarioId::desde(Uuid::from_u128(0xbeef));
    assert_eq!(
        s.asignar
            .asignar_marcas(&admin_plataforma(), SUSPENDIDA, persona, vec![])
            .await,
        Err(ErrorUsuarios::EmpresaSuspendida)
    );
    // Leer sí se puede (como el resto de las consultas); la persona no está, así que no existe.
    assert_eq!(
        s.q.ver_marcas(&admin_plataforma(), SUSPENDIDA, persona).await,
        Err(ErrorUsuarios::NoExiste)
    );
}

#[tokio::test]
async fn asignar_a_alguien_que_no_esta_es_no_existe() {
    let s = servicio().await;
    let nadie = UsuarioId::desde(Uuid::from_u128(0xdead));
    assert_eq!(
        s.asignar
            .asignar_marcas(&admin_plataforma(), A, nadie, vec![M1])
            .await,
        Err(ErrorUsuarios::NoExiste)
    );
}

/// Archiva una marca de la empresa A: deja de estar entre las activas, como lo diría `ConsultaMarcas::marcas_activas`.
fn archivar(s: &Servicio, marca: MarcaId) {
    s.marcas
        .0
        .lock()
        .unwrap()
        .get_mut(&A)
        .unwrap()
        .retain(|m| *m != marca);
}

// Aceptación: 019-R2
#[tokio::test]
async fn una_marca_archivada_se_ignora_y_si_todas_lo_estan_no_ve_ninguna() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    let admin = de(A, "Administrador");
    s.asignar
        .asignar_marcas(&admin, A, persona, vec![M1, M2])
        .await
        .unwrap();
    assert_eq!(
        s.q.marcas_visibles(A, persona).await.unwrap(),
        MarcasVisibles::Solo(vec![M1, M2])
    );
    // Una asignada archivada y otra activa: solo la activa.
    archivar(&s, M1);
    assert_eq!(
        s.q.marcas_visibles(A, persona).await.unwrap(),
        MarcasVisibles::Solo(vec![M2])
    );
    // Todas archivadas: ninguna (no vuelve a ver todas), hasta que le asignen otra.
    archivar(&s, M2);
    assert_eq!(
        s.q.marcas_visibles(A, persona).await.unwrap(),
        MarcasVisibles::Solo(vec![])
    );
    // La lectura de lo asignado sigue mostrándolas, para que el Administrador pueda quitarlas.
    assert_eq!(s.q.ver_marcas(&admin, A, persona).await, Ok(vec![M1, M2]));
    s.asignar
        .asignar_marcas(&admin, A, persona, vec![])
        .await
        .unwrap();
    assert_eq!(
        s.q.marcas_visibles(A, persona).await.unwrap(),
        MarcasVisibles::Todas
    );
}

// Aceptación: 019-R2
#[tokio::test]
async fn las_marcas_archivadas_no_cambian_lo_que_ven_gerencia_y_el_administrador() {
    let s = servicio().await;
    let gerencia = agregar(&s, A, "gerente@renaser.pe", "Gerencia").await;
    s.asignar
        .asignar_marcas(&admin_plataforma(), A, gerencia, vec![M1])
        .await
        .unwrap();
    archivar(&s, M1);
    assert_eq!(
        s.q.marcas_visibles(A, gerencia).await.unwrap(),
        MarcasVisibles::Todas
    );
}

// Seguridad: sin decirle cuáles marcas están activas, quien tiene marcas asignadas no ve ninguna (se niega por defecto).
#[tokio::test]
async fn sin_la_consulta_a_las_marcas_activas_quien_tiene_marcas_asignadas_no_ve_ninguna() {
    let s = servicio().await;
    let persona = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    s.asignar
        .asignar_marcas(&admin_plataforma(), A, persona, vec![M1])
        .await
        .unwrap();
    let sin_marcas =
        ServicioConsultasUsuarios::nuevo(s.almacen.clone(), Empresas::con(&[(A, EstadoEmpresa::Activa)]));
    assert_eq!(
        sin_marcas.marcas_visibles(A, persona).await.unwrap(),
        MarcasVisibles::Solo(vec![])
    );
}

// Aceptación: 028-R7 (issue #49, punto 3)
#[tokio::test]
async fn las_marcas_de_varias_personas_se_leen_de_una_vez_y_cada_una_con_su_regla() {
    let s = servicio().await;
    let admin = admin_plataforma();
    let libre = agregar(&s, A, "libre@renaser.pe", "Marketing").await;
    let restringida = agregar(&s, A, "restringida@renaser.pe", "Marketing").await;
    let de_archivada = agregar(&s, A, "archivada@renaser.pe", "Marketing").await;
    let gerencia = agregar(&s, A, "gerencia@renaser.pe", "Gerencia").await;
    let de_b = agregar(&s, B, "de-b@renaser.pe", "Marketing").await;
    for (persona, marcas) in [
        (restringida, vec![M1, M2]),
        (de_archivada, vec![M2]),
        (gerencia, vec![M2]),
    ] {
        s.asignar
            .asignar_marcas(&admin, A, persona, marcas)
            .await
            .unwrap();
    }
    archivar(&s, M2);
    let pedidas = [libre, restringida, de_archivada, gerencia, de_b];
    let lecturas = s.almacen.lecturas_de_marcas();
    let consultas = s.marcas.consultas();

    let vistas = s.q.marcas_visibles_de(A, &pedidas).await.unwrap();

    // Una lectura de la base y una de las marcas activas para todas, y cada una en el orden en que se pidió.
    assert_eq!(s.almacen.lecturas_de_marcas() - lecturas, 1);
    assert_eq!(s.marcas.consultas() - consultas, 1);
    assert_eq!(
        vistas,
        vec![
            (libre, MarcasVisibles::Todas),
            (restringida, MarcasVisibles::Solo(vec![M1])),
            (de_archivada, MarcasVisibles::Solo(vec![])),
            (gerencia, MarcasVisibles::Todas),
            // Es de B, no de A: se niega por defecto.
            (de_b, MarcasVisibles::Solo(vec![])),
        ]
    );
}

// Aceptación: 028-R7 (issue #49, punto 3)
#[tokio::test]
async fn el_lote_no_pregunta_por_las_marcas_activas_si_nadie_las_necesita_ni_lee_nada_si_esta_vacio() {
    let s = servicio().await;
    let libre = agregar(&s, A, "libre@renaser.pe", "Marketing").await;
    let gerencia = agregar(&s, A, "gerencia@renaser.pe", "Gerencia").await;

    let vistas = s.q.marcas_visibles_de(A, &[libre, gerencia]).await.unwrap();
    assert_eq!(
        vistas,
        vec![(libre, MarcasVisibles::Todas), (gerencia, MarcasVisibles::Todas)]
    );
    assert_eq!((s.almacen.lecturas_de_marcas(), s.marcas.consultas()), (1, 0));

    assert_eq!(s.q.marcas_visibles_de(A, &[]).await.unwrap(), vec![]);
    assert_eq!((s.almacen.lecturas_de_marcas(), s.marcas.consultas()), (1, 0));
}

// Aceptación: 028-R7 (issue #49, punto 3)
#[tokio::test]
async fn pedir_las_marcas_de_una_persona_es_una_lectura_del_lote_de_una() {
    let s = servicio().await;
    let ana = agregar(&s, A, "ana@renaser.pe", "Marketing").await;
    s.asignar
        .asignar_marcas(&admin_plataforma(), A, ana, vec![M1])
        .await
        .unwrap();
    let antes = s.almacen.lecturas_de_marcas();
    assert_eq!(
        s.q.marcas_visibles(A, ana).await.unwrap(),
        MarcasVisibles::Solo(vec![M1])
    );
    assert_eq!(s.almacen.lecturas_de_marcas() - antes, 1);
    // Quien no existe no ve ninguna.
    let nadie = UsuarioId::desde(Uuid::from_u128(0xdead));
    assert_eq!(
        s.q.marcas_visibles(A, nadie).await.unwrap(),
        MarcasVisibles::Solo(vec![])
    );
}
