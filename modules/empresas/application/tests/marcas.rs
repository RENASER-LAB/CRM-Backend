//! Pruebas de los casos de uso de marcas con almacenes en memoria. Cada regla con su camino que debe fallar.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;
mod doble_marcas;

use comun::{EnMemoria, permisos_de};
use doble_marcas::MarcasEnMemoria;
use empresas_api::{ConsultaMarcas, EstadoMarcaPublico};
use empresas_application::{
    ComandosEmpresas, ComandosMarcas, ConsultasMarcas, CrearEmpresa, CrearMarca, EditarMarca, ErrorEmpresas,
    FiltroMarcas, MarcaVista, ServicioComandosEmpresas, ServicioComandosMarcas, ServicioConsultasMarcas,
};
use kernel::{
    Actor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Membresia, Permiso, ROL_ADMINISTRADOR, Version,
};

fn admin_plataforma() -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    }
}

/// Un miembro activo con el rol base `rol` y los permisos con los que nace ese rol ([`permisos_de`]).
fn miembro_de(empresa: EmpresaId, rol: &str) -> Actor {
    miembro_con(empresa, rol, permisos_de(rol))
}

/// Un miembro activo con un rol y los permisos que se le den: así se prueba lo que el Administrador le quita o le suma a un
/// rol.
fn miembro_con(empresa: EmpresaId, rol: &str, permisos: Vec<Permiso>) -> Actor {
    Actor {
        usuario: None,
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: rol.into(),
            permisos,
            marcas: None,
            activa: true,
        }],
    }
}

/// Los permisos iniciales del rol base `rol` sin `quitado`: lo que pasa cuando el Administrador se lo quita al rol.
fn sin_permiso(rol: &str, quitado: Permiso) -> Vec<Permiso> {
    permisos_de(rol).into_iter().filter(|p| *p != quitado).collect()
}

fn nueva(nombre: &str) -> CrearMarca {
    CrearMarca {
        nombre: nombre.into(),
        nombre_corto: "Corto".into(),
        color: "#C8102E".into(),
        hashtag: Some("EscuelaRenaser".into()),
        plantilla_render: Some("escuela_renaser".into()),
    }
}

fn cambio(version: i32) -> EditarMarca {
    EditarMarca {
        version: Version(version),
        nombre: None,
        nombre_corto: None,
        color: None,
        hashtag: None,
        plantilla_render: None,
    }
}

/// Dos empresas ya creadas (A y B) y los dos lados de marcas sobre los mismos almacenes.
struct Sistema {
    a: EmpresaId,
    b: EmpresaId,
    empresas: ServicioComandosEmpresas<EnMemoria>,
    marcas: MarcasEnMemoria,
    c: ServicioComandosMarcas<MarcasEnMemoria, EnMemoria>,
    q: ServicioConsultasMarcas<MarcasEnMemoria, EnMemoria>,
}

impl Sistema {
    /// Crea las empresas A y B como admin-plataforma y arma los servicios sobre los mismos almacenes.
    async fn nuevo(marcas: MarcasEnMemoria) -> Self {
        let almacen = EnMemoria::default();
        let empresas = ServicioComandosEmpresas::nuevo(almacen.clone());
        let mut ids = Vec::new();
        for slug in ["empresa-a", "empresa-b"] {
            let e = empresas
                .crear(
                    &admin_plataforma(),
                    CrearEmpresa {
                        nombre: "Renaser".into(),
                        slug: slug.into(),
                        ruc: None,
                        zona_horaria: None,
                    },
                )
                .await
                .unwrap();
            ids.push(e.id);
        }
        Self {
            a: ids[0],
            b: ids[1],
            empresas,
            c: ServicioComandosMarcas::nuevo(marcas.clone(), almacen.clone()),
            q: ServicioConsultasMarcas::nuevo(marcas.clone(), almacen),
            marcas,
        }
    }

    async fn por_defecto() -> Self {
        Self::nuevo(MarcasEnMemoria::default()).await
    }

    /// Crea una marca como Administrador de la empresa y devuelve su vista.
    async fn marca(&self, empresa: EmpresaId, nombre: &str) -> MarcaVista {
        self.c
            .crear(&miembro_de(empresa, ROL_ADMINISTRADOR), empresa, nueva(nombre))
            .await
            .unwrap()
    }
}

fn filtro(estado: Option<&str>, despues: Option<MarcaId>, limite: u16) -> FiltroMarcas {
    FiltroMarcas {
        estado: estado.map(Into::into),
        despues,
        limite: Limite::desde(Some(limite)),
    }
}

#[tokio::test]
async fn el_administrador_y_admin_plataforma_crean_y_la_marca_nace_activa_con_el_color_en_minusculas() {
    let s = Sistema::por_defecto().await;
    for (actor, nombre) in [
        (miembro_de(s.a, ROL_ADMINISTRADOR), "Escuela"),
        (admin_plataforma(), "Kelin"),
    ] {
        let m = s.c.crear(&actor, s.a, nueva(nombre)).await.unwrap();
        assert_eq!(
            (m.estado, m.version, m.color.as_str(), m.empresa),
            ("activa", Version(1), "#c8102e", s.a)
        );
    }
    assert_eq!(s.marcas.total(), 2);
}

#[tokio::test]
async fn otro_rol_recibe_sin_permiso_y_quien_no_es_de_la_empresa_no_la_ve_y_no_se_guarda_nada() {
    let s = Sistema::por_defecto().await;
    for rol in [
        "Gerencia",
        "Marketing",
        "Coordinación de marketing",
        "Atención al cliente",
    ] {
        let e =
            s.c.crear(&miembro_de(s.a, rol), s.a, nueva("Escuela"))
                .await
                .unwrap_err();
        assert_eq!(e, ErrorEmpresas::SinPermiso, "{rol}");
    }
    // Un Administrador de B no puede crear en A: A se le oculta.
    let e =
        s.c.crear(&miembro_de(s.b, ROL_ADMINISTRADOR), s.a, nueva("Escuela"))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorEmpresas::NoExiste);
    // Sin ninguna membresía, tampoco.
    let sin = Actor {
        usuario: None,
        admin_plataforma: false,
        membresias: vec![],
    };
    assert_eq!(
        s.c.crear(&sin, s.a, nueva("Escuela")).await.unwrap_err(),
        ErrorEmpresas::NoExiste
    );
    assert_eq!(s.marcas.total(), 0);
}

#[tokio::test]
async fn una_empresa_que_no_existe_o_esta_suspendida_no_recibe_marcas() {
    let s = Sistema::por_defecto().await;
    let admin = admin_plataforma();
    let fantasma = EmpresaId::desde(uuid::Uuid::from_u128(999));
    assert_eq!(
        s.c.crear(&admin, fantasma, nueva("Escuela")).await.unwrap_err(),
        ErrorEmpresas::NoExiste
    );
    s.empresas.suspender(&admin, s.a).await.unwrap();
    // Admin-plataforma ve la empresa suspendida y se le dice por qué no; el Administrador de la empresa ya no la ve.
    assert_eq!(
        s.c.crear(&admin, s.a, nueva("Escuela")).await.unwrap_err(),
        ErrorEmpresas::EmpresaSuspendida
    );
    assert_eq!(
        s.c.crear(&miembro_de(s.a, ROL_ADMINISTRADOR), s.a, nueva("Escuela"))
            .await
            .unwrap_err(),
        ErrorEmpresas::NoExiste
    );
    assert_eq!(s.marcas.total(), 0);
}

#[tokio::test]
async fn los_datos_invalidos_dicen_el_campo_y_no_guardan() {
    let s = Sistema::por_defecto().await;
    let administrador = miembro_de(s.a, ROL_ADMINISTRADOR);
    let casos = [
        (
            CrearMarca {
                nombre: "K".into(),
                ..nueva("x")
            },
            "nombre",
        ),
        (
            CrearMarca {
                nombre_corto: "  ".into(),
                ..nueva("Kelin")
            },
            "nombre_corto",
        ),
        (
            CrearMarca {
                color: "rojo".into(),
                ..nueva("Kelin")
            },
            "color",
        ),
        (
            CrearMarca {
                color: "#fff".into(),
                ..nueva("Kelin")
            },
            "color",
        ),
        (
            CrearMarca {
                plantilla_render: Some("Con Espacio".into()),
                ..nueva("Kelin")
            },
            "plantilla_render",
        ),
    ];
    for (datos, campo) in casos {
        match s.c.crear(&administrador, s.a, datos).await.unwrap_err() {
            ErrorEmpresas::DatoInvalido(d) => assert_eq!(d.campo, campo),
            otro => panic!("se esperaba dato inválido en {campo}: {otro:?}"),
        }
    }
    assert_eq!(s.marcas.total(), 0);
}

#[tokio::test]
async fn el_nombre_no_se_repite_en_la_empresa_pero_si_en_otra() {
    let s = Sistema::por_defecto().await;
    s.marca(s.a, "Escuela Renaser").await;
    let e =
        s.c.crear(&miembro_de(s.a, ROL_ADMINISTRADOR), s.a, nueva("Escuela Renaser"))
            .await
            .unwrap_err();
    assert_eq!(e, ErrorEmpresas::MarcaRepetida);
    // La misma marca en otra empresa es otra marca.
    s.marca(s.b, "Escuela Renaser").await;
    assert_eq!(s.marcas.total(), 2);
}

#[tokio::test]
async fn editar_sube_la_version_y_la_vieja_es_conflicto() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    let administrador = miembro_de(s.a, ROL_ADMINISTRADOR);
    let editada =
        s.c.editar(
            &administrador,
            s.a,
            m.id,
            EditarMarca {
                color: Some("#00FF00".into()),
                ..cambio(1)
            },
        )
        .await
        .unwrap();
    assert_eq!(
        (editada.color.as_str(), editada.version, editada.nombre.as_str()),
        ("#00ff00", Version(2), "Kelin")
    );
    // Repetir la misma edición con la versión vieja choca.
    let e =
        s.c.editar(
            &administrador,
            s.a,
            m.id,
            EditarMarca {
                color: Some("#0000ff".into()),
                ..cambio(1)
            },
        )
        .await
        .unwrap_err();
    assert_eq!(e, ErrorEmpresas::MarcaConflictoVersion);
}

#[tokio::test]
async fn editar_rechaza_cambios_vacios_datos_malos_nombre_repetido_y_marca_ajena() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    s.marca(s.a, "Paraíso").await;
    let ajena = s.marca(s.b, "Kelin de B").await;
    let administrador = miembro_de(s.a, ROL_ADMINISTRADOR);
    let vacio =
        s.c.editar(&administrador, s.a, m.id, cambio(1))
            .await
            .unwrap_err();
    assert!(matches!(vacio, ErrorEmpresas::DatoInvalido(d) if d.campo == "cambios"));
    let malo = EditarMarca {
        color: Some("azul".into()),
        ..cambio(1)
    };
    assert!(matches!(
        s.c.editar(&administrador, s.a, m.id, malo).await.unwrap_err(),
        ErrorEmpresas::DatoInvalido(d) if d.campo == "color"
    ));
    let repetido = EditarMarca {
        nombre: Some("Paraíso".into()),
        ..cambio(1)
    };
    assert_eq!(
        s.c.editar(&administrador, s.a, m.id, repetido).await.unwrap_err(),
        ErrorEmpresas::MarcaRepetida
    );
    // Una marca de B no se edita desde A: para A no existe.
    let color = EditarMarca {
        color: Some("#000000".into()),
        ..cambio(1)
    };
    assert_eq!(
        s.c.editar(&administrador, s.a, ajena.id, color)
            .await
            .unwrap_err(),
        ErrorEmpresas::MarcaNoExiste
    );
    // Sin permiso, ni se mira lo demás.
    let marketing = miembro_de(s.a, "Marketing");
    assert_eq!(
        s.c.editar(&marketing, s.a, m.id, cambio(1)).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
}

#[tokio::test]
async fn archivar_y_activar_cambian_el_estado_y_repetir_no_sube_la_version() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    let administrador = miembro_de(s.a, ROL_ADMINISTRADOR);
    let a1 = s.c.archivar(&administrador, s.a, m.id).await.unwrap();
    let a2 = s.c.archivar(&administrador, s.a, m.id).await.unwrap();
    assert_eq!(
        (a1.estado, a1.version, a2.version),
        ("archivada", Version(2), Version(2))
    );
    let v = s.c.activar(&administrador, s.a, m.id).await.unwrap();
    assert_eq!((v.estado, v.version), ("activa", Version(3)));
    // Archivar no borra: la marca sigue ahí.
    assert_eq!(s.marcas.total(), 1);
}

#[tokio::test]
async fn archivar_y_activar_exigen_permiso_y_que_la_marca_exista_en_la_empresa() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    let ajena = s.marca(s.b, "Otra").await;
    let marketing = miembro_de(s.a, "Marketing");
    assert_eq!(
        s.c.archivar(&marketing, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert_eq!(
        s.c.activar(&marketing, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    // La Gerencia lee pero no archiva ni edita (decisión del dueño, 2026-12-15).
    let gerencia = miembro_de(s.a, "Gerencia");
    assert_eq!(
        s.c.archivar(&gerencia, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert_eq!(
        s.c.editar(&gerencia, s.a, m.id, cambio(1)).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert!(s.q.ver(&gerencia, s.a, m.id).await.is_ok());
    let administrador = miembro_de(s.a, ROL_ADMINISTRADOR);
    assert_eq!(
        s.c.archivar(&administrador, s.a, ajena.id).await.unwrap_err(),
        ErrorEmpresas::MarcaNoExiste
    );
    // La marca de A sigue activa tras los intentos fallidos.
    assert_eq!(s.q.ver(&administrador, s.a, m.id).await.unwrap().estado, "activa");
}

#[tokio::test]
async fn cualquier_miembro_lee_las_marcas_de_su_empresa_y_nadie_las_de_otra() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    s.marca(s.b, "De B").await;
    let marketing = miembro_de(s.a, "Marketing");
    let lista = s.q.listar(&marketing, s.a, filtro(None, None, 10)).await.unwrap();
    assert_eq!(lista.datos.len(), 1);
    assert_eq!(lista.datos[0].nombre, "Kelin");
    assert_eq!(s.q.ver(&marketing, s.a, m.id).await.unwrap().id, m.id);
    // Un miembro de B no ve ni la lista ni una marca de A: la empresa se le oculta.
    let de_b = miembro_de(s.b, ROL_ADMINISTRADOR);
    assert_eq!(
        s.q.listar(&de_b, s.a, filtro(None, None, 10)).await.unwrap_err(),
        ErrorEmpresas::NoExiste
    );
    assert_eq!(
        s.q.ver(&de_b, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::NoExiste
    );
    // Y la marca de A, pedida con la empresa B, no existe.
    assert_eq!(
        s.q.ver(&de_b, s.b, m.id).await.unwrap_err(),
        ErrorEmpresas::MarcaNoExiste
    );
}

#[tokio::test]
async fn listar_pagina_con_cursor_y_filtra_por_estado() {
    let s = Sistema::por_defecto().await;
    let admin = miembro_de(s.a, ROL_ADMINISTRADOR);
    let mut ids = Vec::new();
    for n in ["Uno", "Dos", "Tres"] {
        ids.push(s.marca(s.a, n).await.id);
    }
    s.c.archivar(&admin, s.a, ids[1]).await.unwrap();
    let p1 = s.q.listar(&admin, s.a, filtro(None, None, 2)).await.unwrap();
    assert_eq!((p1.datos.len(), p1.siguiente), (2, Some(ids[1])));
    let p2 =
        s.q.listar(&admin, s.a, filtro(None, p1.siguiente, 2))
            .await
            .unwrap();
    assert_eq!((p2.datos.len(), p2.siguiente), (1, None));
    let activas =
        s.q.listar(&admin, s.a, filtro(Some("activa"), None, 10))
            .await
            .unwrap();
    assert_eq!(
        activas.datos.iter().map(|v| v.id).collect::<Vec<_>>(),
        vec![ids[0], ids[2]]
    );
    let malo =
        s.q.listar(&admin, s.a, filtro(Some("borrada"), None, 10))
            .await
            .unwrap_err();
    assert!(matches!(malo, ErrorEmpresas::DatoInvalido(d) if d.campo == "estado"));
}

#[tokio::test]
async fn la_consulta_publica_da_la_marca_de_su_empresa_y_solo_las_activas() {
    let s = Sistema::por_defecto().await;
    let admin = miembro_de(s.a, ROL_ADMINISTRADOR);
    let activa = s.marca(s.a, "Activa").await;
    let archivada = s.marca(s.a, "Archivada").await;
    let ajena = s.marca(s.b, "Ajena").await;
    s.c.archivar(&admin, s.a, archivada.id).await.unwrap();
    let publica = s.q.marca(s.a, activa.id).await.unwrap().unwrap();
    assert_eq!(
        (publica.nombre.as_str(), publica.color.as_str(), publica.estado),
        ("Activa", "#c8102e", EstadoMarcaPublico::Activa)
    );
    let vieja = s.q.marca(s.a, archivada.id).await.unwrap().unwrap();
    assert_eq!(vieja.estado, EstadoMarcaPublico::Archivada);
    // De otra empresa no sale, aunque se conozca su id.
    assert_eq!(s.q.marca(s.a, ajena.id).await.unwrap(), None);
    let activas = s.q.marcas_activas(s.a).await.unwrap();
    assert_eq!(activas.iter().map(|m| m.id).collect::<Vec<_>>(), vec![activa.id]);
    assert!(
        s.q.marcas_activas(s.b)
            .await
            .unwrap()
            .iter()
            .all(|m| m.id == ajena.id)
    );
}

#[tokio::test]
async fn marcas_activas_recorre_todas_las_paginas() {
    let s = Sistema::por_defecto().await;
    let total = usize::from(Limite::MAXIMO) * 2 + 5;
    for i in 0..total {
        s.marca(s.a, &format!("Marca {i:03}")).await;
    }
    let activas = s.q.marcas_activas(s.a).await.unwrap();
    assert_eq!(activas.len(), total);
    let mut ordenadas = activas.iter().map(|m| m.id).collect::<Vec<_>>();
    ordenadas.sort();
    ordenadas.dedup();
    assert_eq!(ordenadas.len(), total, "sin repetidas ni saltadas");
}

#[tokio::test]
async fn si_el_almacen_cae_el_error_es_no_disponible() {
    let s = Sistema::nuevo(MarcasEnMemoria::caido()).await;
    let admin = miembro_de(s.a, ROL_ADMINISTRADOR);
    let esperado = ErrorEmpresas::Almacen(ErrorAlmacen::NoDisponible);
    assert_eq!(
        s.c.crear(&admin, s.a, nueva("Kelin")).await.unwrap_err(),
        esperado
    );
    assert_eq!(
        s.q.listar(&admin, s.a, filtro(None, None, 10)).await.unwrap_err(),
        esperado
    );
    assert_eq!(
        s.q.marcas_activas(s.a).await.unwrap_err(),
        ErrorAlmacen::NoDisponible
    );
}

#[tokio::test]
async fn la_plantilla_de_render_se_guarda_se_cambia_se_quita_y_vacia_es_dato_invalido() {
    let s = Sistema::por_defecto().await;
    let administrador = miembro_de(s.a, ROL_ADMINISTRADOR);
    let m = s.marca(s.a, "Escuela").await;
    assert_eq!(m.plantilla_render.as_deref(), Some("escuela_renaser"));
    // Editar otro campo no la toca.
    let color = EditarMarca {
        color: Some("#00FF00".into()),
        ..cambio(1)
    };
    let m = s.c.editar(&administrador, s.a, m.id, color).await.unwrap();
    assert_eq!(m.plantilla_render.as_deref(), Some("escuela_renaser"));
    // Cambiarla.
    let otra = EditarMarca {
        plantilla_render: Some(Some("renaser_consulting".into())),
        ..cambio(2)
    };
    let m = s.c.editar(&administrador, s.a, m.id, otra).await.unwrap();
    assert_eq!(m.plantilla_render.as_deref(), Some("renaser_consulting"));
    // Vacía o mala es dato inválido y no cambia nada.
    for mala in ["", "Con Espacio"] {
        let cambio_malo = EditarMarca {
            plantilla_render: Some(Some(mala.into())),
            ..cambio(3)
        };
        assert!(matches!(
            s.c.editar(&administrador, s.a, m.id, cambio_malo).await.unwrap_err(),
            ErrorEmpresas::DatoInvalido(d) if d.campo == "plantilla_render"
        ));
    }
    // Some(None) la quita: la marca deja de usar plantillas.
    let quitar = EditarMarca {
        plantilla_render: Some(None),
        ..cambio(3)
    };
    let m = s.c.editar(&administrador, s.a, m.id, quitar).await.unwrap();
    assert_eq!(m.plantilla_render, None);
}

// Aceptación: 021-R1
// Seguridad: quitarle `marcas:manejar` a un rol le cierra crear, editar, archivar y activar.
#[tokio::test]
async fn sin_el_permiso_marcas_manejar_ningun_comando_pasa_aunque_el_rol_sea_el_del_administrador() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    let sin = miembro_con(
        s.a,
        ROL_ADMINISTRADOR,
        sin_permiso(ROL_ADMINISTRADOR, Permiso::MarcasManejar),
    );
    assert_eq!(
        s.c.crear(&sin, s.a, nueva("Otra")).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert_eq!(
        s.c.editar(&sin, s.a, m.id, cambio(1)).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert_eq!(
        s.c.archivar(&sin, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert_eq!(
        s.c.activar(&sin, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    // Nada cambió, y lo demás que su rol sí tiene sigue funcionando.
    assert_eq!(s.marcas.total(), 1);
    assert_eq!(s.q.ver(&sin, s.a, m.id).await.unwrap().estado, "activa");
}

// Aceptación: 021-R4
// Seguridad: la empresa ajena sigue oculta aunque el rol tenga el permiso.
#[tokio::test]
async fn el_permiso_marcas_manejar_vale_solo_en_su_empresa() {
    let s = Sistema::por_defecto().await;
    let de_b = miembro_con(
        s.b,
        "Rol propio",
        vec![Permiso::MarcasManejar, Permiso::MarcasVer],
    );
    assert_eq!(
        s.c.crear(&de_b, s.a, nueva("Escuela")).await.unwrap_err(),
        ErrorEmpresas::NoExiste
    );
    assert_eq!(s.marcas.total(), 0);
}

// Regla 021: el Administrador le da `marcas:manejar` a Marketing y Marketing maneja las marcas.
#[tokio::test]
async fn si_el_administrador_le_da_el_permiso_a_marketing_marketing_maneja_las_marcas() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    let mut permisos = permisos_de("Marketing");
    permisos.push(Permiso::MarcasManejar);
    let marketing = miembro_con(s.a, "Marketing", permisos);
    let nueva_marca = s.c.crear(&marketing, s.a, nueva("Escuela")).await.unwrap();
    let editada = EditarMarca {
        nombre: Some("Kelin 2".into()),
        ..cambio(1)
    };
    assert_eq!(
        s.c.editar(&marketing, s.a, m.id, editada).await.unwrap().nombre,
        "Kelin 2"
    );
    assert_eq!(
        s.c.archivar(&marketing, s.a, m.id).await.unwrap().estado,
        "archivada"
    );
    assert_eq!(s.c.activar(&marketing, s.a, m.id).await.unwrap().estado, "activa");
    assert_eq!(
        s.q.ver(&marketing, s.a, nueva_marca.id).await.unwrap().nombre,
        "Escuela"
    );
}

// Aceptación: 021-R1
// Seguridad: quitarle `marcas:ver` a un rol le cierra listar y ver, y se le dice «sin permiso».
#[tokio::test]
async fn sin_el_permiso_de_ver_marcas_no_se_listan_ni_se_ven() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    let sin = miembro_con(s.a, "Marketing", sin_permiso("Marketing", Permiso::MarcasVer));
    assert_eq!(
        s.q.listar(&sin, s.a, filtro(None, None, 10)).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert_eq!(
        s.q.ver(&sin, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    // Quien no es de la empresa sigue sin saber que existe.
    let de_b = miembro_de(s.b, ROL_ADMINISTRADOR);
    assert_eq!(
        s.q.ver(&de_b, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::NoExiste
    );
}

// Regla 021: el Administrador le da `marcas:ver` a un rol que no lo tenía y ese rol ya las ve.
#[tokio::test]
async fn si_el_administrador_le_da_marcas_ver_a_un_rol_nuevo_ese_rol_las_ve() {
    let s = Sistema::por_defecto().await;
    let m = s.marca(s.a, "Kelin").await;
    let vacio = miembro_con(s.a, "Rol propio", vec![]);
    assert_eq!(
        s.q.ver(&vacio, s.a, m.id).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    assert_eq!(
        s.q.listar(&vacio, s.a, filtro(None, None, 10)).await.unwrap_err(),
        ErrorEmpresas::SinPermiso
    );
    let con = miembro_con(s.a, "Rol propio", vec![Permiso::MarcasVer]);
    assert_eq!(s.q.ver(&con, s.a, m.id).await.unwrap().id, m.id);
    let lista = s.q.listar(&con, s.a, filtro(None, None, 10)).await.unwrap();
    assert_eq!(lista.datos.len(), 1);
    assert_eq!(lista.datos[0].id, m.id);
}
