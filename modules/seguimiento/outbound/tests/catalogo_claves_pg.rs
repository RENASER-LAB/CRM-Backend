//! Que no vuelva a pasar (issue #51): toda clave foránea del diseño aprobado (`docs/bd/bd.sql`) en una tabla de `seguimiento` cuyo
//! destino ya existe en la base tiene su clave foránea real. Compara el diseño con `pg_constraint` de una base migrada por completo.
//! La comparación y sus reglas están en `platform/tests/apoyo/catalogo.rs`, que comparte con `ia-outbound`; aquí van las de
//! seguimiento. `campañas` y `formulario_preguntas` no existen todavía: sus claves no se exigen (el análisis las salta solo porque el
//! destino no está en la base) y aparecerán en esta prueba cuando alguien cree la tabla. La de `oportunidades.producto_id` a
//! `ventas.productos` la pone la migración 0004 de VENTAS (excepción a ARCH-04, spec 020): esta prueba la exige cuando la base
//! compartida ya tiene ventas migrado, y `ventas-outbound` (`clave_de_oportunidades_pg.rs`) la prueba siempre.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas la prueba con base se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

#[path = "../../../../platform/tests/apoyo/catalogo.rs"]
mod catalogo;

use catalogo::{Catalogo, Clave, Reglas, clave_de_la_linea, claves_del_diseno, comparar, nuevas_sin_mirar};
use comun::pool_migrado;
use std::collections::{HashMap, HashSet};

/// Las reglas de seguimiento: su esquema; el diseño dice «membresías» y la base apunta a la persona (`cambiado_por`, `autor_id`),
/// salvo a quien se ASIGNA algo (`asesor_id`, `responsable_id`), que apunta a `usuarios.membresias (empresa_id, usuario_id)`: tiene
/// que ser de la empresa. Una excepción: `interacciones.contacto_id` no tiene clave propia a contactos porque el contacto sale de la
/// oportunidad y la clave `(empresa_id, contacto_id, oportunidad_id)` a `oportunidades` ya obliga a que coincida (0001).
const REGLAS: Reglas = Reglas {
    esquemas: &["seguimiento"],
    equivalentes: &[("membresias", "usuarios", "usuarios")],
    por_columna: &[
        (
            "seguimiento",
            "oportunidades",
            "asesor_id",
            "usuarios",
            "membresias",
        ),
        (
            "seguimiento",
            "tareas",
            "responsable_id",
            "usuarios",
            "membresias",
        ),
    ],
    excepciones: &[(
        "seguimiento",
        "interacciones",
        "contacto_id",
        "lo cubre la clave compuesta a oportunidades (empresa_id, contacto_id, oportunidad_id), que a su vez apunta a contactos",
    )],
};
/// (esquema, tabla, columna): las claves que agrega el issue #51. Si alguna no aparece entre las comprobadas, la prueba falla aunque
/// el resto esté bien: así un cambio en el análisis no las deja sin mirar.
const NUEVAS: [(&str, &str, &str); 5] = [
    ("seguimiento", "oportunidades", "marca_id"),
    ("seguimiento", "leads", "canal_id"),
    ("seguimiento", "leads", "publicacion_id"),
    ("seguimiento", "oportunidad_etapas", "cambiado_por"),
    ("seguimiento", "interacciones", "autor_id"),
];

/// Las claves foráneas del diseño aprobado, leídas del `bd.sql` del repositorio.
fn diseno() -> Vec<Clave> {
    claves_del_diseno(include_str!("../../../../docs/bd/bd.sql"))
}

/// La prueba que importa: en la base migrada no falta ninguna clave del diseño que ya se pueda poner, y las cinco de #51 están entre
/// las comprobadas.
// Aceptación: 018-A32
#[tokio::test]
async fn ninguna_clave_del_diseno_con_destino_existente_falta_en_seguimiento() {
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
    // Que no pase en vacío: si el análisis dejara de reconocer las tablas, nada se compararía.
    assert!(
        res.comprobadas.len() >= 8,
        "solo se compararon {}",
        res.comprobadas.len()
    );
    assert_eq!(
        nuevas_sin_mirar(&res, &NUEVAS),
        Vec::<String>::new(),
        "claves de #51 sin comprobar"
    );
}

/// Un catálogo de mentira con las cinco claves de #51 y las tablas que necesitan, para probar la comparación sin base.
fn catalogo_de_mentira() -> Catalogo {
    let clave = |t: &str, c: &str, de: &str, d: &str| Clave {
        esquema: "seguimiento".into(),
        tabla: t.into(),
        columnas: [c.to_owned()].into(),
        destino_esquema: de.into(),
        destino: d.into(),
        con_empresa: false,
    };
    let reales = vec![
        clave("oportunidades", "marca_id", "empresas", "marcas"),
        clave("leads", "canal_id", "conversaciones", "canales"),
        clave("leads", "publicacion_id", "publicaciones", "publicaciones"),
        clave("oportunidad_etapas", "cambiado_por", "usuarios", "usuarios"),
        clave("interacciones", "autor_id", "usuarios", "usuarios"),
        clave("oportunidades", "asesor_id", "usuarios", "membresias"),
    ];
    let mut columnas: HashMap<(String, String), HashSet<String>> = HashMap::new();
    for (t, c) in [
        ("oportunidades", "marca_id"),
        ("oportunidades", "asesor_id"),
        ("leads", "canal_id"),
        ("leads", "publicacion_id"),
        ("oportunidad_etapas", "cambiado_por"),
        ("interacciones", "autor_id"),
    ] {
        columnas
            .entry(("seguimiento".into(), t.into()))
            .or_default()
            .extend([c.to_owned(), "empresa_id".to_owned()]);
    }
    let esquemas_de = [
        ("marcas", "empresas"),
        ("canales", "conversaciones"),
        ("publicaciones", "publicaciones"),
        ("membresias", "usuarios"),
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

/// El diseño de las cinco claves de #51 más la del asesor, en la forma de `bd.sql` (con `empresa_id` salvo `cambiado_por` y
/// `autor_id`, que el diseño también lleva con él).
fn diseno_de_mentira() -> Vec<Clave> {
    [
        "ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);",
        "ALTER TABLE leads ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES canales (empresa_id, id);",
        "ALTER TABLE leads ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);",
        "ALTER TABLE oportunidad_etapas ADD FOREIGN KEY (empresa_id, cambiado_por) REFERENCES membresias (empresa_id, id);",
        "ALTER TABLE interacciones ADD FOREIGN KEY (empresa_id, autor_id) REFERENCES membresias (empresa_id, id);",
        "ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, asesor_id) REFERENCES membresias (empresa_id, id);",
    ]
    .iter()
    .map(|l| clave_de_la_linea(l).unwrap())
    .collect()
}

/// La comparación sabe fallar: con cualquiera de las seis claves quitada de la base, la reporta; con todas, no dice nada. Y el
/// asesor se compara contra `usuarios.membresias`, no contra `usuarios.usuarios` (regla por columna). Sin base.
// Aceptación: 018-A32
#[test]
fn la_comparacion_detecta_la_falta_de_cualquiera_de_las_claves() {
    let diseno = diseno_de_mentira();
    let res = comparar(&diseno, &catalogo_de_mentira(), &REGLAS);
    assert_eq!(res.faltan, Vec::<String>::new());
    assert_eq!(nuevas_sin_mirar(&res, &NUEVAS), Vec::<String>::new());
    for i in 0..catalogo_de_mentira().reales.len() {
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
    // El asesor apuntando a la persona en vez de a la membresía no cubre la clave del diseño.
    let mut mal = catalogo_de_mentira();
    mal.reales[5].destino = "usuarios".into();
    assert_eq!(comparar(&diseno, &mal, &REGLAS).faltan.len(), 1);
}
