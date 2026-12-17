//! Que no vuelva a pasar (issue #46): toda clave foránea del diseño aprobado (`docs/bd/bd.sql`) en una tabla de `archivos`,
//! `ia` o `publicaciones`, cuyo destino ya existe en la base, tiene su clave foránea real. Compara el diseño con `pg_constraint`
//! de una base migrada por completo (en el orden de `crm_api::migrar`).
//!
//! La comparación (y sus dos reglas: `empresa_id` no cuenta y «membresías» vale por `usuarios.usuarios`) está en
//! `platform/tests/apoyo/catalogo.rs`, que comparte con `seguimiento-outbound`; aquí solo van las reglas de `ia`: esquemas,
//! excepciones y las claves nuevas del issue #46. Lo que el diseño tiene y todavía no se puede poner va en [`REGLAS`], con su
//! razón.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas la prueba con base se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

#[path = "../../../../platform/tests/apoyo/catalogo.rs"]
mod catalogo;

use catalogo::{Catalogo, Clave, Reglas, clave_de_la_linea, claves_del_diseno, comparar, nuevas_sin_mirar};
use comun::pool_migrado;
use std::collections::{HashMap, HashSet};

/// Las reglas de `ia`: los tres esquemas que revisa; el diseño dice «membresías» y la base apunta a la persona; y la clave que hoy
/// rompería el flujo (la publicación se crea después de encolar el trabajo).
const REGLAS: Reglas = Reglas {
    esquemas: &["archivos", "ia", "publicaciones"],
    equivalentes: &[("membresias", "usuarios", "usuarios")],
    por_columna: &[],
    excepciones: &[(
        "ia",
        "ia_trabajos",
        "publicacion_id",
        "la publicación se crea después de encolar el trabajo (pedido.rs → entrega.rs); issue #54 y 0003_claves_foraneas.sql",
    )],
};
/// (esquema, tabla, columna): las nueve claves que agrega el issue #46. Si alguna no aparece entre las comprobadas, la prueba
/// falla aunque el resto esté bien: así un cambio en el análisis no las deja sin mirar.
const NUEVAS: [(&str, &str, &str); 9] = [
    ("archivos", "archivos", "subido_por"),
    ("ia", "conexiones_ia", "titular_id"),
    ("ia", "ia_trabajos", "solicitado_por"),
    ("ia", "ia_trabajos", "lamina_orden"),
    ("ia", "ia_ejecuciones", "solicitado_por"),
    ("ia", "ia_ejecuciones", "conversacion_id"),
    ("ia", "ia_llamadas", "aprobada_por"),
    ("publicaciones", "publicaciones", "autor_id"),
    ("publicaciones", "publicacion_revisiones", "revisor_id"),
];

/// Las claves foráneas del diseño aprobado, leídas del `bd.sql` del repositorio.
fn diseno() -> Vec<Clave> {
    claves_del_diseno(include_str!("../../../../docs/bd/bd.sql"))
}

/// La prueba que importa: en la base migrada no falta ninguna clave del diseño que ya se pueda poner, y las nueve de #46
/// están entre las comprobadas.
#[tokio::test]
async fn ninguna_clave_del_diseno_con_destino_existente_falta_en_la_base() {
    let Some(pool) = pool_migrado().await else { return };
    let res = comparar(
        &diseno(),
        &catalogo::catalogo(&pool, REGLAS.esquemas).await,
        &REGLAS,
    );
    assert!(
        res.faltan.is_empty(),
        "faltan claves foráneas del diseño: {:#?}",
        res.faltan
    );
    eprintln!(
        "claves del diseño comprobadas (sin empresa_id sola): {}",
        res.comprobadas.len()
    );
    // Que no pase en vacío: si el análisis dejara de reconocer las tablas, nada se compararía.
    assert!(
        res.comprobadas.len() >= 15,
        "solo se compararon {}",
        res.comprobadas.len()
    );
    assert_eq!(
        nuevas_sin_mirar(&res, &NUEVAS),
        Vec::<String>::new(),
        "claves de #46 sin comprobar"
    );
}

/// Un catálogo de mentira con las nueve claves de #46 (más una de otro esquema con el mismo nombre de tabla) y las tablas que
/// ellas necesitan, para probar la comparación sin base.
fn catalogo_de_mentira() -> Catalogo {
    let clave = |e: &str, t: &str, c: &str, de: &str, d: &str| Clave {
        esquema: e.into(),
        tabla: t.into(),
        columnas: [c.to_owned()].into(),
        destino_esquema: de.into(),
        destino: d.into(),
        con_empresa: false,
    };
    let reales = NUEVAS
        .iter()
        .map(|(e, t, c)| match *c {
            "lamina_orden" => Clave {
                columnas: ["publicacion_id".to_owned(), "lamina_orden".to_owned()].into(),
                ..clave(e, t, c, "publicaciones", "publicacion_laminas")
            },
            "conversacion_id" => clave(e, t, c, "conversaciones", "conversaciones"),
            _ => clave(e, t, c, "usuarios", "usuarios"),
        })
        .collect();
    let mut columnas: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for (e, t, c) in NUEVAS {
        columnas.entry((e.into(), t.into())).or_default().extend([
            c.to_owned(),
            "empresa_id".to_owned(),
            "publicacion_id".to_owned(),
        ]);
    }
    let esquemas_de = [
        ("membresias", "usuarios"),
        ("publicacion_laminas", "publicaciones"),
        ("conversaciones", "conversaciones"),
    ]
    .into_iter()
    .map(|(t, e)| (t.to_owned(), vec![e.to_owned()]))
    .collect();
    Catalogo {
        reales,
        columnas,
        esquemas_de,
    }
}

/// El diseño de las nueve claves de #46, en la forma de `bd.sql` (con `empresa_id` en cada una).
fn diseno_de_las_nuevas() -> Vec<Clave> {
    claves_del_diseno_de(&NUEVAS.map(|(_, t, c)| match c {
        "lamina_orden" => format!("ALTER TABLE {t} ADD FOREIGN KEY (empresa_id, publicacion_id, lamina_orden) REFERENCES publicacion_laminas (empresa_id, publicacion_id, orden);"),
        "conversacion_id" => format!("ALTER TABLE {t} ADD FOREIGN KEY (empresa_id, conversacion_id) REFERENCES conversaciones (empresa_id, id);"),
        _ => format!("ALTER TABLE {t} ADD FOREIGN KEY (empresa_id, {c}) REFERENCES membresias (empresa_id, id);"),
    }))
}

/// Como [`claves_del_diseno`] pero sin el mínimo de decenas de claves, para las pruebas con un diseño chico.
fn claves_del_diseno_de(lineas: &[String]) -> Vec<Clave> {
    lineas.iter().map(|l| clave_de_la_linea(l).unwrap()).collect()
}

/// La comparación sabe fallar: con cualquiera de las nueve claves quitada de la base, la reporta; con todas, no dice nada
/// (regla I-001). Sin base.
#[test]
fn la_comparacion_detecta_la_falta_de_cualquiera_de_las_nueve() {
    let diseno = diseno_de_las_nuevas();
    let completo = catalogo_de_mentira();
    let res = comparar(&diseno, &completo, &REGLAS);
    assert_eq!(res.faltan, Vec::<String>::new());
    assert_eq!(nuevas_sin_mirar(&res, &NUEVAS), Vec::<String>::new());
    for i in 0..NUEVAS.len() {
        let mut roto = catalogo_de_mentira();
        let quitada = roto.reales.remove(i);
        let faltan = comparar(&diseno, &roto, &REGLAS).faltan;
        assert_eq!(
            faltan.len(),
            1,
            "sin {}.{}: {faltan:?}",
            quitada.esquema,
            quitada.tabla
        );
        assert!(
            faltan[0].starts_with(&format!("{}.{} ", quitada.esquema, quitada.tabla)),
            "{faltan:?}"
        );
    }
}

/// Cruzar tablas por nombre no basta: una clave del mismo nombre de tabla en otro esquema o hacia otro destino no cubre la
/// del diseño. Sin base.
#[test]
fn una_clave_de_otro_esquema_o_de_otro_destino_no_cubre_la_del_diseno() {
    let diseno = diseno_de_las_nuevas();
    let mut otro_esquema = catalogo_de_mentira();
    otro_esquema.reales[0].esquema = "publicaciones".into();
    assert_eq!(comparar(&diseno, &otro_esquema, &REGLAS).faltan.len(), 1);
    let mut otro_destino = catalogo_de_mentira();
    otro_destino.reales[1].destino_esquema = "empresas".into();
    assert_eq!(comparar(&diseno, &otro_destino, &REGLAS).faltan.len(), 1);
    // Con el destino sin crear todavía no se exige.
    let mut sin_destino = catalogo_de_mentira();
    sin_destino.esquemas_de.remove("conversaciones");
    assert!(comparar(&diseno, &sin_destino, &REGLAS).faltan.is_empty());
}

/// La excepción de `ia_trabajos.publicacion_id` no cuenta como falta ni como comprobada. Sin base.
#[test]
fn la_excepcion_documentada_no_se_exige() {
    let diseno = claves_del_diseno_de(&[
        "ALTER TABLE ia_trabajos ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);".into(),
    ]);
    let mut cat = catalogo_de_mentira();
    cat.esquemas_de
        .insert("publicaciones".into(), vec!["publicaciones".into()]);
    let res = comparar(&diseno, &cat, &REGLAS);
    assert!(res.faltan.is_empty() && res.comprobadas.is_empty(), "{res:?}");
}
