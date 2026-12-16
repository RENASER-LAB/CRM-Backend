//! Ver y listar publicaciones: el mismo permiso que pedir (cuatro roles sí, Atención al cliente no, lo ajeno se oculta), el
//! filtro por estado, la página con cursor y la publicación que no existe. Aceptación de los requisitos 9 y 14 de la spec 012.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Membresia, Permiso, UsuarioId};
use publicaciones_application::ports::inbound::{
    ConsultasPublicaciones, ErrorConsultas, FiltroPublicaciones,
};
use publicaciones_application::ports::outbound::{
    CursorPublicaciones, EstadoDeEmpresa, LeerPublicaciones, PublicacionId, PublicacionVista,
    ResumenPublicacion,
};
use publicaciones_application::use_cases::ServicioConsultasPublicaciones;
use publicaciones_domain::{Estado, Proporcion};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use usuarios_domain::permisos_iniciales;
use uuid::Uuid;

const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xE1));
const OTRA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xE2));
const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0xA1));

/// Un actor con el rol base `rol` y sus permisos iniciales.
fn actor(rol: &str, empresa: EmpresaId) -> Actor {
    actor_con(rol, empresa, permisos_iniciales(rol))
}

/// Un actor con un rol activo en `empresa` y justo los permisos dados.
fn actor_con(rol: &str, empresa: EmpresaId, permisos: Vec<Permiso>) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(0xC1))),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: rol.into(),
            permisos,
            activa: true,
        }],
    }
}

fn resumen(n: u128, estado: Estado) -> ResumenPublicacion {
    ResumenPublicacion {
        id: PublicacionId::desde(Uuid::from_u128(n)),
        marca: MARCA,
        formato: "carrusel".into(),
        titulo: format!("Publicación {n}"),
        estado,
        creado_en: OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(i64::try_from(n).unwrap()),
        laminas: 3,
        portada: None,
    }
}

fn vista(n: u128) -> PublicacionVista {
    PublicacionVista {
        id: PublicacionId::desde(Uuid::from_u128(n)),
        marca: MARCA,
        autor: Uuid::from_u128(0xC1),
        campana: None,
        formato: "carrusel".into(),
        origen: "agente".into(),
        proporcion: Proporcion::Retrato,
        titulo: "Título".into(),
        texto: "Texto".into(),
        estado: Estado::PorAprobar,
        creado_en: OffsetDateTime::UNIX_EPOCH,
        laminas: Vec::new(),
        hashtags: Vec::new(),
        avisos: Vec::new(),
    }
}

/// Lo que se le pidió a la lectura en `listar`, para comprobar qué le llegó.
type Pedido = (Option<Estado>, Option<CursorPublicaciones>, u16);

/// La lectura en memoria: las filas de la empresa `EMPRESA`, de la más nueva a la más vieja, y una sola vista.
#[derive(Clone, Default)]
struct LecturaMem {
    filas: Vec<ResumenPublicacion>,
    vista: Option<PublicacionVista>,
    pedidos: Arc<Mutex<Vec<Pedido>>>,
}

impl LeerPublicaciones for LecturaMem {
    async fn ver(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
    ) -> Result<Option<PublicacionVista>, ErrorAlmacen> {
        Ok(self.vista.clone().filter(|v| empresa == EMPRESA && v.id == id))
    }

    async fn listar(
        &self,
        empresa: EmpresaId,
        estado: Option<Estado>,
        despues: Option<CursorPublicaciones>,
        limite: Limite,
    ) -> Result<Vec<ResumenPublicacion>, ErrorAlmacen> {
        self.pedidos
            .lock()
            .unwrap()
            .push((estado, despues, limite.valor()));
        if empresa != EMPRESA {
            return Ok(Vec::new());
        }
        Ok(self
            .filas
            .iter()
            .filter(|f| estado.is_none_or(|e| f.estado == e))
            .filter(|f| despues.is_none_or(|c| (f.creado_en, f.id) < (c.creado_en, c.id)))
            .take(usize::from(limite.valor()) + 1)
            .cloned()
            .collect())
    }
}

/// La empresa `EMPRESA` existe y está activa o suspendida según `activa`; otra, no existe.
struct EmpresasMem {
    activa: bool,
}

impl EstadoDeEmpresa for EmpresasMem {
    async fn esta_activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok((empresa == EMPRESA).then_some(self.activa))
    }
}

fn servicio(lectura: LecturaMem) -> ServicioConsultasPublicaciones<LecturaMem, EmpresasMem> {
    ServicioConsultasPublicaciones::nuevo(lectura, EmpresasMem { activa: true })
}

fn filtro(estado: Option<&str>, limite: u16) -> FiltroPublicaciones<'_> {
    FiltroPublicaciones {
        estado,
        despues: None,
        limite: Limite::desde(Some(limite)),
    }
}

#[tokio::test]
async fn cuatro_roles_ven_y_listan() {
    for rol in [
        "Marketing",
        "Coordinación de marketing",
        "Gerencia",
        "Administrador",
    ] {
        let lectura = LecturaMem {
            filas: vec![resumen(2, Estado::PorAprobar)],
            vista: Some(vista(2)),
            ..LecturaMem::default()
        };
        let s = servicio(lectura);
        let a = actor(rol, EMPRESA);
        let pagina = s.listar(&a, EMPRESA, filtro(None, 10)).await.unwrap();
        assert_eq!(pagina.datos.len(), 1, "{rol}");
        let v = s
            .ver(&a, EMPRESA, PublicacionId::desde(Uuid::from_u128(2)))
            .await
            .unwrap();
        assert_eq!(v.titulo, "Título", "{rol}");
    }
}

#[tokio::test]
async fn atencion_al_cliente_no_ve_nada() {
    let s = servicio(LecturaMem {
        filas: vec![resumen(2, Estado::PorAprobar)],
        vista: Some(vista(2)),
        ..LecturaMem::default()
    });
    let a = actor("Atención al cliente", EMPRESA);
    assert_eq!(
        s.listar(&a, EMPRESA, filtro(None, 10)).await.unwrap_err(),
        ErrorConsultas::SinPermiso
    );
    assert_eq!(
        s.ver(&a, EMPRESA, PublicacionId::desde(Uuid::from_u128(2)))
            .await
            .unwrap_err(),
        ErrorConsultas::SinPermiso
    );
}

#[tokio::test]
async fn lo_ajeno_se_oculta_y_no_se_toca_la_lectura() {
    let lectura = LecturaMem {
        filas: vec![resumen(2, Estado::PorAprobar)],
        vista: Some(vista(2)),
        ..LecturaMem::default()
    };
    let pedidos = Arc::clone(&lectura.pedidos);
    let s = servicio(lectura);
    // Una persona de otra empresa, y una empresa que no existe.
    let ajena = actor("Gerencia", OTRA);
    assert_eq!(
        s.listar(&ajena, EMPRESA, filtro(None, 10)).await.unwrap_err(),
        ErrorConsultas::Oculto
    );
    assert_eq!(
        s.ver(&ajena, EMPRESA, PublicacionId::desde(Uuid::from_u128(2)))
            .await
            .unwrap_err(),
        ErrorConsultas::Oculto
    );
    assert_eq!(
        s.listar(&actor("Gerencia", OTRA), OTRA, filtro(None, 10))
            .await
            .unwrap_err(),
        ErrorConsultas::Oculto
    );
    assert!(pedidos.lock().unwrap().is_empty(), "no debió leer nada");
}

#[tokio::test]
async fn una_empresa_suspendida_se_oculta() {
    let s = ServicioConsultasPublicaciones::nuevo(LecturaMem::default(), EmpresasMem { activa: false });
    assert_eq!(
        s.listar(&actor("Gerencia", EMPRESA), EMPRESA, filtro(None, 10))
            .await
            .unwrap_err(),
        ErrorConsultas::Oculto
    );
}

#[tokio::test]
async fn una_publicacion_que_no_existe_o_es_de_otra_empresa_no_existe() {
    let s = servicio(LecturaMem {
        vista: Some(vista(2)),
        ..LecturaMem::default()
    });
    let a = actor("Marketing", EMPRESA);
    let e = s
        .ver(&a, EMPRESA, PublicacionId::desde(Uuid::from_u128(99)))
        .await
        .unwrap_err();
    assert_eq!(e, ErrorConsultas::NoExiste);
}

#[tokio::test]
async fn el_filtro_de_estado_llega_a_la_lectura_y_uno_desconocido_se_rechaza() {
    let lectura = LecturaMem {
        filas: vec![
            resumen(3, Estado::Borrador),
            resumen(2, Estado::PorAprobar),
            resumen(1, Estado::Aprobada),
        ],
        ..LecturaMem::default()
    };
    let pedidos = Arc::clone(&lectura.pedidos);
    let s = servicio(lectura);
    let a = actor("Marketing", EMPRESA);
    let pagina = s
        .listar(&a, EMPRESA, filtro(Some("por_aprobar"), 10))
        .await
        .unwrap();
    assert_eq!(pagina.datos.len(), 1);
    assert_eq!(pagina.datos[0].estado, Estado::PorAprobar);
    assert_eq!(pedidos.lock().unwrap()[0].0, Some(Estado::PorAprobar));
    let e = s
        .listar(&a, EMPRESA, filtro(Some("volando"), 10))
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorConsultas::Invalido { campo: "estado", .. }),
        "{e:?}"
    );
    assert_eq!(
        pedidos.lock().unwrap().len(),
        1,
        "el estado inválido no llega a la lectura"
    );
}

#[tokio::test]
async fn la_pagina_trae_el_cursor_de_su_ultima_fila_y_con_el_se_sigue() {
    let s = servicio(LecturaMem {
        filas: vec![
            resumen(5, Estado::PorAprobar),
            resumen(4, Estado::PorAprobar),
            resumen(3, Estado::PorAprobar),
            resumen(2, Estado::PorAprobar),
            resumen(1, Estado::PorAprobar),
        ],
        ..LecturaMem::default()
    });
    let a = actor("Marketing", EMPRESA);
    let primera = s.listar(&a, EMPRESA, filtro(None, 2)).await.unwrap();
    let ids: Vec<u128> = primera.datos.iter().map(|f| f.id.valor().as_u128()).collect();
    assert_eq!(ids, [5, 4]);
    let cursor = primera.siguiente.expect("hay otra página");
    assert_eq!(cursor.id.valor().as_u128(), 4);
    let segunda = s
        .listar(
            &a,
            EMPRESA,
            FiltroPublicaciones {
                despues: Some(cursor),
                ..filtro(None, 2)
            },
        )
        .await
        .unwrap();
    let ids: Vec<u128> = segunda.datos.iter().map(|f| f.id.valor().as_u128()).collect();
    assert_eq!(ids, [3, 2]);
    let tercera = s
        .listar(
            &a,
            EMPRESA,
            FiltroPublicaciones {
                despues: segunda.siguiente,
                ..filtro(None, 2)
            },
        )
        .await
        .unwrap();
    assert_eq!(tercera.datos.len(), 1);
    assert!(tercera.siguiente.is_none(), "la última página no trae cursor");
}

// Aceptación: 021-R2 · Seguridad: sin `publicaciones:ver` no se lista ni se ve, aunque el rol pueda pedir.
#[tokio::test]
async fn sin_el_permiso_de_ver_no_se_lista_ni_se_ve() {
    let s = servicio(LecturaMem {
        filas: vec![resumen(2, Estado::PorAprobar)],
        vista: Some(vista(2)),
        ..LecturaMem::default()
    });
    let sin = actor_con(
        "Marketing",
        EMPRESA,
        permisos_iniciales("Marketing")
            .into_iter()
            .filter(|p| *p != Permiso::PublicacionesVer)
            .collect(),
    );
    assert_eq!(
        s.listar(&sin, EMPRESA, filtro(None, 10)).await.unwrap_err(),
        ErrorConsultas::SinPermiso
    );
    assert_eq!(
        s.ver(&sin, EMPRESA, PublicacionId::desde(Uuid::from_u128(2)))
            .await
            .unwrap_err(),
        ErrorConsultas::SinPermiso
    );
}

// Aceptación: 021-R2: el Administrador le da `publicaciones:ver` a Atención al cliente y ya ve y lista.
#[tokio::test]
async fn si_el_administrador_le_da_el_permiso_de_ver_a_atencion_al_cliente_ya_ve() {
    let s = servicio(LecturaMem {
        filas: vec![resumen(2, Estado::PorAprobar)],
        vista: Some(vista(2)),
        ..LecturaMem::default()
    });
    let mut permisos = permisos_iniciales("Atención al cliente");
    permisos.push(Permiso::PublicacionesVer);
    let a = actor_con("Atención al cliente", EMPRESA, permisos);
    assert_eq!(
        s.listar(&a, EMPRESA, filtro(None, 10)).await.unwrap().datos.len(),
        1
    );
    assert!(
        s.ver(&a, EMPRESA, PublicacionId::desde(Uuid::from_u128(2)))
            .await
            .is_ok()
    );
}
