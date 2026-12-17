//! Seguridad de chats (spec 017): la cuenta de servicio cruzada, la seguridad por fila y los privilegios de `crm_app` directo
//! en la base, las claves foráneas entre empresas, la migración 0008 y las entradas hostiles. Cada prueba lleva el id de su
//! escenario (`017-A#`). Todas se demostraron fallando: se rompió a propósito lo que protegen, se vio caer la prueba y se
//! restauró (la evidencia está en la entrega de la pieza).
//!
//! Necesitan la base de prueba; sin ella se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use axum::http::{Method, StatusCode};
use comun::chats::{Mundo, externo, telefono};
use kernel::{EmpresaId, Permiso};
use plataforma::bd::transaccion_de;
use serde_json::json;
use sqlx::PgPool;
use std::collections::BTreeSet;
use uuid::Uuid;

/// Las tablas del módulo con empresa.
const TABLAS: [&str; 11] = [
    "canales",
    "lineas_whatsapp",
    "linea_usos",
    "plantillas",
    "respuestas_rapidas",
    "conversaciones",
    "mensajes",
    "salidas",
    "conversacion_pases",
    "notas",
    "auditoria",
];

/// El código de error de PostgreSQL de una sentencia que falló (`None` si no falló o no fue de la base).
fn codigo<T>(r: Result<T, sqlx::Error>) -> Option<String> {
    match r {
        Err(sqlx::Error::Database(d)) => d.code().map(|c| c.into_owned()),
        _ => None,
    }
}

/// Corre una sentencia como `crm_app` en una transacción fijada a esa empresa (o a ninguna) y devuelve el código de error. La
/// transacción se deshace siempre.
async fn como_app(pool: &PgPool, empresa: Option<&str>, sentencia: &str) -> Option<String> {
    let mut tx = match empresa {
        Some(e) => transaccion_de(pool, EmpresaId::desde(Uuid::parse_str(e).unwrap()))
            .await
            .unwrap(),
        None => plataforma::bd::transaccion(pool).await.unwrap(),
    };
    let r = sqlx::query(sqlx::AssertSqlSafe(sentencia.to_owned()))
        .execute(&mut *tx)
        .await;
    let c = codigo(r);
    tx.rollback().await.unwrap();
    c
}

#[tokio::test]
async fn ya_no_existen_las_rutas_de_la_cuenta_de_servicio_y_una_cuenta_sin_persona_no_ve_nada() {
    // Aceptación: 017-A25
    // Seguridad: las rutas que tuvo la cuenta de servicio de cada número ya no existen para nadie (404); una cuenta de servicio sin
    // persona enlazada ve como inexistente la empresa.
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let rutas_retiradas = [
        (
            Method::POST,
            format!("/v1/bot/empresas/{}/mensajes-entrantes", m.empresa),
        ),
        (
            Method::POST,
            format!("/v1/bot/empresas/{}/cola-salida/arrendar", m.empresa),
        ),
        (
            Method::POST,
            format!(
                "/v1/bot/empresas/{}/cola-salida/{}/confirmacion",
                m.empresa,
                Uuid::new_v4()
            ),
        ),
        (
            Method::POST,
            format!("/v1/bot/empresas/{}/conversaciones/{chat}/pase", m.empresa),
        ),
        (
            Method::POST,
            format!(
                "/v1/bot/empresas/{}/conversaciones/{chat}/calificacion",
                m.empresa
            ),
        ),
        (
            Method::POST,
            format!(
                "/v1/bot/empresas/{}/conversaciones/{chat}/mensajes-del-bot",
                m.empresa
            ),
        ),
        (
            Method::POST,
            m.ruta(&format!("conversaciones/{chat}/devolver-al-bot")),
        ),
    ];
    let cuerpo = json!({"telefono_contacto": telefono(), "contenido": "x", "id_externo": externo()});
    // Una persona con todos los permisos de chats, el admin-plataforma, una cuenta de servicio sin persona y sin token.
    for (metodo, ruta) in &rutas_retiradas {
        for token in [
            Some(m.ana.0.as_str()),
            Some(m.admin.0.as_str()),
            Some("admin"),
            Some("persona:servicio@x.pe"),
            None,
        ] {
            let (s, _, _) =
                comun::pedir_como(&m.app, token, metodo.clone(), ruta, Some(cuerpo.clone())).await;
            assert_eq!(s, StatusCode::NOT_FOUND, "{token:?} {ruta}");
        }
    }
    assert_eq!(
        m.contar("mensajes", "autor_tipo = 'contacto' AND contenido = 'x'")
            .await,
        0,
        "nada de lo que se mandó a esas rutas se guardó"
    );
    // Una cuenta de servicio (sin correo, sin persona enlazada) no ve ni toca nada de la empresa.
    for (metodo, ruta, cuerpo) in [
        (Method::GET, m.ruta("lineas"), None),
        (Method::GET, m.ruta("conversaciones"), None),
        (Method::GET, m.ruta(&format!("conversaciones/{chat}")), None),
        (
            Method::POST,
            m.ruta(&format!("conversaciones/{chat}/tomar")),
            None,
        ),
        (
            Method::POST,
            m.ruta(&format!("conversaciones/{chat}/mensajes")),
            Some(json!({"contenido": "x"})),
        ),
        (Method::GET, m.ruta("auditoria"), None),
    ] {
        let (s, _, _) = comun::pedir_como(&m.app, Some("persona:servicio@x.pe"), metodo, &ruta, cuerpo).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{ruta}");
    }
    assert_eq!(m.contar("mensajes", "autor_tipo = 'equipo'").await, 0);
}

#[tokio::test]
async fn una_empresa_no_ve_ni_escribe_las_filas_de_otra_directo_en_la_base() {
    // Aceptación: 017-A27
    let Some(a) = Mundo::montar().await else { return };
    let b = Mundo::montar().await.unwrap();
    for mundo in [&a, &b] {
        let chat = mundo.chat_de(&mundo.ana.0).await;
        mundo
            .como(
                &mundo.ana.0,
                Method::POST,
                &format!("conversaciones/{chat}/mensajes"),
                Some(json!({"contenido": "hola"})),
            )
            .await;
    }
    a.como(
        &a.ana.0,
        Method::POST,
        &format!("conversaciones/{}/notas", a.chat_esperando().await),
        Some(json!({"texto": "x"})),
    )
    .await;
    let chat_de_a = a.chat_de(&a.ana.0).await;
    a.como(
        &a.ana.0,
        Method::POST,
        &format!("conversaciones/{chat_de_a}/pasar"),
        Some(json!({"a": a.luis.1, "nota": "x"})),
    )
    .await;
    for tabla in TABLAS {
        let todas = format!("SELECT count(*) FROM conversaciones.{tabla}");
        // Sin empresa fijada, la app no ve ninguna fila.
        let mut tx = plataforma::bd::transaccion(&a.pool).await.unwrap();
        let (n,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(todas.clone()))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, 0, "{tabla} sin empresa fijada");
        tx.rollback().await.unwrap();
        // FORCE: ni el dueño de la tabla ve filas sin fijar una empresa.
        let mut tx = plataforma::bd::transaccion(&a.dueno).await.unwrap();
        let (n,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(todas.clone()))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(
            n, 0,
            "{tabla}: el dueño vio filas sin empresa fijada (falta FORCE)"
        );
        tx.rollback().await.unwrap();
        // Con la empresa A fijada, solo las suyas.
        let mut tx = transaccion_de(&a.pool, EmpresaId::desde(Uuid::parse_str(&a.empresa).unwrap()))
            .await
            .unwrap();
        let (vistas,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(todas))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        let (de_otra,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM conversaciones.{tabla} WHERE empresa_id = '{}'",
            b.empresa
        )))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(de_otra, 0, "{tabla}: la empresa A vio filas de la B");
        if !["linea_usos", "respuestas_rapidas"].contains(&tabla) {
            assert!(vistas >= 1, "{tabla}: la empresa A debería ver las suyas");
        }
    }
    // Escribir una fila de B con la empresa A fijada: la política lo rechaza (42501), en cada tabla con datos sencillos.
    for sentencia in [
        format!(
            "INSERT INTO conversaciones.respuestas_rapidas (empresa_id, titulo, texto) VALUES ('{}', 'x', 'y')",
            b.empresa
        ),
        format!(
            "INSERT INTO conversaciones.auditoria (empresa_id, actor_tipo, accion, entidad, resultado) VALUES ('{}', 'sistema', 'x', 'y', 'hecho')",
            b.empresa
        ),
    ] {
        let c = como_app(&a.pool, Some(&a.empresa), &sentencia).await;
        assert_eq!(c.as_deref(), Some("42501"), "{sentencia}");
    }
    // Y la política también protege al UPDATE: sin empresa fijada no toca ninguna fila.
    let mut tx = plataforma::bd::transaccion(&a.pool).await.unwrap();
    let tocadas = sqlx::query("UPDATE conversaciones.conversaciones SET version = version + 1")
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    tx.rollback().await.unwrap();
    assert_eq!(tocadas, 0);
}

#[tokio::test]
async fn la_app_no_borra_no_corrige_lo_que_no_se_corrige_y_no_apaga_la_seguridad() {
    // Aceptación: 017-A28
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/mensajes"),
        Some(json!({"contenido": "hola"})),
    )
    .await;
    m.como(
        &m.ana.0,
        Method::POST,
        &format!("conversaciones/{chat}/notas"),
        Some(json!({"texto": "x"})),
    )
    .await;
    let e = Some(m.empresa.as_str());
    for tabla in TABLAS {
        // Los usos de un número se reemplazan enteros al editarlo: de esa tabla la app sí borra (solo con `chats:administrar`).
        let mut verbos = vec![format!("TRUNCATE conversaciones.{tabla}")];
        if tabla != "linea_usos" {
            verbos.push(format!("DELETE FROM conversaciones.{tabla}"));
        }
        for verbo in verbos {
            assert_eq!(
                como_app(&m.pool, e, &verbo).await.as_deref(),
                Some("42501"),
                "{verbo}"
            );
        }
        for apagar in [
            format!("ALTER TABLE conversaciones.{tabla} DISABLE ROW LEVEL SECURITY"),
            format!("ALTER TABLE conversaciones.{tabla} NO FORCE ROW LEVEL SECURITY"),
            format!("DROP TABLE conversaciones.{tabla}"),
        ] {
            assert_eq!(
                como_app(&m.pool, e, &apagar).await.as_deref(),
                Some("42501"),
                "{apagar}"
            );
        }
    }
    // Lo que nunca se corrige: la auditoría, las notas, los pases y el contenido de un mensaje.
    for corregir in [
        "UPDATE conversaciones.auditoria SET accion = 'otra'",
        "UPDATE conversaciones.notas SET texto = 'otro'",
        "UPDATE conversaciones.conversacion_pases SET motivo = 'otro'",
        "UPDATE conversaciones.mensajes SET contenido = 'otro'",
        "UPDATE conversaciones.mensajes SET autor_tipo = 'equipo'",
        "UPDATE conversaciones.mensajes SET conversacion_id = gen_random_uuid()",
        "UPDATE conversaciones.mensajes SET canal_id = gen_random_uuid()",
        "UPDATE conversaciones.conversaciones SET contacto_id = gen_random_uuid()",
        "UPDATE conversaciones.conversaciones SET empresa_id = gen_random_uuid()",
        "UPDATE conversaciones.salidas SET mensaje_id = gen_random_uuid()",
    ] {
        assert_eq!(
            como_app(&m.pool, e, corregir).await.as_deref(),
            Some("42501"),
            "{corregir}"
        );
    }
    // Lo que sí cambia: el estado de la entrega y el chat.
    for permitido in [
        "UPDATE conversaciones.mensajes SET estado_entrega = 'leido' WHERE false",
        "UPDATE conversaciones.conversaciones SET ultimo_mensaje_en = now() WHERE false",
        "UPDATE conversaciones.salidas SET estado = 'terminada' WHERE false",
    ] {
        assert_eq!(como_app(&m.pool, e, permitido).await, None, "{permitido}");
    }
    // Los números, las plantillas y las respuestas rápidas los administra el Administrador por la app (D8): crear y cambiar lo
    // editable se puede; lo que identifica a la fila (empresa, teléfono, canal, id externo) nunca se corrige.
    for permitido in [
        "UPDATE conversaciones.lineas_whatsapp SET responsable_id = NULL, version = version WHERE false",
        "UPDATE conversaciones.canales SET nombre = 'x' WHERE false",
        "UPDATE conversaciones.plantillas SET estado_meta = 'aprobada', cuerpo = 'x' WHERE false",
        "UPDATE conversaciones.respuestas_rapidas SET titulo = 'x', texto = 'y' WHERE false",
        "DELETE FROM conversaciones.linea_usos WHERE false",
    ] {
        assert_eq!(como_app(&m.pool, e, permitido).await, None, "{permitido}");
    }
    for corregir in [
        "UPDATE conversaciones.lineas_whatsapp SET telefono_e164 = '+51900000000'",
        "UPDATE conversaciones.lineas_whatsapp SET empresa_id = gen_random_uuid()",
        "UPDATE conversaciones.canales SET id_externo = 'otro'",
        "UPDATE conversaciones.canales SET empresa_id = gen_random_uuid()",
        "UPDATE conversaciones.plantillas SET canal_id = gen_random_uuid()",
        "UPDATE conversaciones.plantillas SET empresa_id = gen_random_uuid()",
        "UPDATE conversaciones.respuestas_rapidas SET empresa_id = gen_random_uuid()",
        "UPDATE conversaciones.linea_usos SET uso = 'otro'",
    ] {
        assert_eq!(
            como_app(&m.pool, e, corregir).await.as_deref(),
            Some("42501"),
            "{corregir}"
        );
    }
}

#[tokio::test]
async fn el_catalogo_de_permisos_trae_los_de_chats_y_es_igual_al_enum() {
    // Aceptación: 017-A29
    let Some(m) = Mundo::montar().await else { return };
    let mut tx = plataforma::bd::transaccion(&m.pool).await.unwrap();
    let codigos: Vec<(String,)> = sqlx::query_as("SELECT codigo FROM usuarios.permisos")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let base: BTreeSet<String> = codigos.into_iter().map(|(c,)| c).collect();
    let enum_: BTreeSet<String> = Permiso::TODOS.iter().map(|p| p.codigo().to_owned()).collect();
    assert!(
        base.is_superset(&enum_),
        "el enum tiene un permiso que la base no"
    );
    assert!(
        enum_.contains("chats:ver") && enum_.contains("chats:atender") && enum_.contains("chats:administrar")
    );
    assert_eq!(
        Permiso::TODOS.len(),
        20,
        "18 de las fases anteriores y los 2 de documentos (spec 025)"
    );
    // Y cada rol base de una empresa nueva nace con los suyos: Gerencia y Marketing leen, Atención y Coordinación atienden.
    let permisos = |token: &str| {
        let (m, token) = (&m, token.to_owned());
        async move {
            let (_, v) = m.como(&token, Method::GET, "lineas", None).await;
            v
        }
    };
    let _ = permisos(&m.gerencia.0).await;
    for (token, atiende) in [
        (&m.gerencia.0, false),
        (&m.marketing.0, false),
        (&m.ana.0, true),
        (&m.luis.0, true),
        (&m.admin.0, true),
    ] {
        let (s, _) = m.como(token, Method::GET, "lineas", None).await;
        assert_eq!(s, StatusCode::OK);
        let (s, _) = m
            .como(
                token,
                Method::POST,
                &format!("conversaciones/{}/notas", Uuid::new_v4()),
                Some(json!({"texto": "x"})),
            )
            .await;
        assert_eq!(
            s == StatusCode::NOT_FOUND,
            atiende,
            "con permiso llega a buscar el chat (404); sin él, 403"
        );
    }
}

/// Una base aparte (creada y borrada por la prueba), migrada hasta la 0007 de usuarios, con dos empresas «viejas» que tienen
/// sus 5 roles base, un rol propio y un permiso que el Administrador ya había ajustado. Aplica la 0008 y devuelve los permisos
/// de chats de cada rol y si la seguridad por fila quedó forzada.
async fn aplicar_la_0008_a_empresas_viejas(
    url_dueno: &str,
) -> (Vec<std::collections::BTreeMap<String, Vec<String>>>, bool) {
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use std::str::FromStr;
    let nombre = format!("crm_mig0008_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = plataforma::bd::conectar(url_dueno, 1).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(url_dueno).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = async {
        plataforma::bd::migrar(&pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await.unwrap();
        let mut hasta_la_0007 = usuarios_outbound::migraciones();
        hasta_la_0007.create_schema(usuarios_outbound::ESQUEMA);
        hasta_la_0007.dangerous_set_table_name(format!("{}._sqlx_migrations", usuarios_outbound::ESQUEMA));
        hasta_la_0007.run_to(7, &pool).await.unwrap();
        let mut empresas = Vec::new();
        for slug in ["vieja-uno", "vieja-dos"] {
            let id: Uuid = sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ($1, $2) RETURNING id")
                .bind("Empresa vieja")
                .bind(slug)
                .fetch_one(&pool)
                .await
                .unwrap();
            let mut tx = transaccion_de(&pool, EmpresaId::desde(id)).await.unwrap();
            for rol in ["Administrador", "Gerencia", "Marketing", "Coordinación de marketing", "Atención al cliente", "Propio"] {
                sqlx::query("INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema) VALUES ($1, $2, $3)")
                    .bind(id)
                    .bind(rol)
                    .bind(rol != "Propio")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
            }
            // Un ajuste que el Administrador ya había hecho: Gerencia maneja personas.
            sqlx::query(
                "INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
                 SELECT empresa_id, id, 'personas:manejar' FROM usuarios.roles WHERE nombre = 'Gerencia'",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            empresas.push(id);
        }
        plataforma::bd::migrar(&pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await.unwrap();
        let mut por_empresa = Vec::new();
        for id in empresas {
            let mut tx = transaccion_de(&pool, EmpresaId::desde(id)).await.unwrap();
            let filas: Vec<(String, Option<String>)> = sqlx::query_as(
                "SELECT r.nombre, rp.permiso_codigo FROM usuarios.roles r
                 LEFT JOIN usuarios.rol_permisos rp ON rp.empresa_id = r.empresa_id AND rp.rol_id = r.id
                      AND (rp.permiso_codigo LIKE 'chats:%' OR rp.permiso_codigo = 'personas:manejar')
                 ORDER BY r.nombre, rp.permiso_codigo",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            let mut por_rol: std::collections::BTreeMap<String, Vec<String>> = Default::default();
            for (rol, permiso) in filas {
                por_rol.entry(rol).or_default().extend(permiso);
            }
            por_empresa.push(por_rol);
        }
        let forzadas: bool = sqlx::query_scalar(
            "SELECT bool_and(relforcerowsecurity) FROM pg_class
             WHERE oid IN ('usuarios.roles'::regclass, 'usuarios.membresias'::regclass, 'usuarios.rol_permisos'::regclass)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        (por_empresa, forzadas)
    }
    .await;
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    resultado
}

#[tokio::test]
async fn la_migracion_0008_da_los_permisos_de_chats_a_las_empresas_que_ya_existian() {
    // Aceptación: 017-A30
    let Ok(url_dueno) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    let (por_empresa, forzadas) = aplicar_la_0008_a_empresas_viejas(&url_dueno).await;
    let esperado: std::collections::BTreeMap<String, Vec<String>> = [
        (
            "Administrador",
            vec!["chats:administrar", "chats:atender", "chats:ver"],
        ),
        ("Atención al cliente", vec!["chats:atender", "chats:ver"]),
        ("Coordinación de marketing", vec!["chats:atender", "chats:ver"]),
        // Gerencia conserva lo que ya le había dado el Administrador (`personas:manejar`) y suma solo ver.
        ("Gerencia", vec!["chats:ver", "personas:manejar"]),
        ("Marketing", vec!["chats:ver"]),
        ("Propio", vec![]),
    ]
    .into_iter()
    .map(|(r, p)| (r.to_owned(), p.into_iter().map(str::to_owned).collect()))
    .collect();
    assert_eq!(por_empresa, vec![esperado.clone(), esperado]);
    assert!(
        forzadas,
        "la 0008 dejó sin FORCE la seguridad por fila de alguna tabla"
    );
}

#[tokio::test]
async fn una_clave_foranea_compuesta_rechaza_mezclar_empresas_directo_en_la_base() {
    // Aceptación: 017-A33
    let Some(a) = Mundo::montar().await else { return };
    let b = Mundo::montar().await.unwrap();
    let chat_a = a.chat_de(&a.ana.0).await;
    let chat_b = b.chat_esperando().await;
    let contacto_b: Uuid = b
        .escalar(&format!(
            "SELECT contacto_id FROM conversaciones.conversaciones WHERE id = '{chat_b}'"
        ))
        .await;
    // Como dueño de las tablas y con la empresa A fijada: un chat de A con el contacto, el número, la persona o el chat de B.
    let intentos = [
        format!(
            "INSERT INTO conversaciones.conversaciones (empresa_id, contacto_id, canal_id) VALUES ('{}', '{contacto_b}', '{}')",
            a.empresa, a.linea
        ),
        format!(
            "INSERT INTO conversaciones.conversaciones (empresa_id, contacto_id, canal_id) VALUES ('{}', '{contacto_b}', '{}')",
            a.empresa, b.linea
        ),
        format!(
            "INSERT INTO conversaciones.mensajes (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido) VALUES ('{}', '{chat_b}', '{}', 'contacto', 'texto', 'x')",
            a.empresa, b.linea
        ),
        format!(
            "INSERT INTO conversaciones.notas (empresa_id, conversacion_id, contacto_id, autor_id, texto) VALUES ('{}', '{chat_a}', '{contacto_b}', '{}', 'x')",
            a.empresa, a.ana.1
        ),
        format!(
            "INSERT INTO conversaciones.conversacion_pases (empresa_id, conversacion_id, a_id, destino, motivo) VALUES ('{}', '{chat_a}', '{}', 'persona', 'x')",
            a.empresa, b.ana.1
        ),
        format!(
            "UPDATE conversaciones.lineas_whatsapp SET responsable_id = '{}' WHERE canal_id = '{}'",
            b.ana.1, a.linea
        ),
        format!(
            "UPDATE conversaciones.conversaciones SET asesor_id = '{}', estado = 'equipo' WHERE id = '{chat_a}'",
            b.luis.1
        ),
        format!(
            "INSERT INTO conversaciones.plantillas (empresa_id, canal_id, nombre, idioma, categoria, cuerpo) VALUES ('{}', '{}', 'p', 'es', 'utilidad', 'x')",
            a.empresa, b.linea
        ),
    ];
    for sentencia in intentos {
        let mut tx = transaccion_de(&a.dueno, EmpresaId::desde(Uuid::parse_str(&a.empresa).unwrap()))
            .await
            .unwrap();
        let r = sqlx::query(sqlx::AssertSqlSafe(sentencia.clone()))
            .execute(&mut *tx)
            .await;
        assert_eq!(codigo(r).as_deref(), Some("23503"), "{sentencia}");
        tx.rollback().await.unwrap();
    }
    // Por la API: pasar a una persona de otra empresa, un chat o una plantilla ajenos.
    let (s, v) = a
        .como(
            &a.ana.0,
            Method::POST,
            &format!("conversaciones/{chat_a}/pasar"),
            Some(json!({"a": b.luis.1, "nota": "x"})),
        )
        .await;
    assert_eq!(
        (s, v["error"]["campo"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("a")),
        "{v}"
    );
    let (s, _) = a
        .como(
            &a.ana.0,
            Method::POST,
            &format!("conversaciones/{chat_b}/notas"),
            Some(json!({"texto": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(b.contar("notas", "true").await, 0);
    assert_eq!(a.contar("conversacion_pases", "destino = 'persona'").await, 0);
}

#[tokio::test]
async fn las_entradas_hostiles_se_rechazan_o_son_solo_texto() {
    // Aceptación: 017-A32
    let Some(m) = Mundo::montar().await else { return };
    let chat = m.chat_de(&m.ana.0).await;
    let ruta = format!("conversaciones/{chat}/mensajes");
    let peligrosos = [
        "'; DROP TABLE conversaciones.mensajes; --",
        "100% _seguro_ \\",
        "\"comillas\" y 'simples'",
        "\u{202e}rtl y ñandú 😀",
    ];
    for texto in peligrosos {
        let (s, v) = m
            .como(&m.ana.0, Method::POST, &ruta, Some(json!({"contenido": texto})))
            .await;
        assert_eq!(
            (s, v["contenido"].as_str()),
            (StatusCode::CREATED, Some(texto)),
            "{texto}"
        );
    }
    assert_eq!(
        m.contar("mensajes", "autor_tipo = 'equipo'").await,
        4,
        "la tabla sigue ahí y guardó el texto tal cual"
    );
    for malo in ["con\u{0}nulo", "\u{7}", &"a".repeat(4097)] {
        let (s, v) = m
            .como(&m.ana.0, Method::POST, &ruta, Some(json!({"contenido": malo})))
            .await;
        assert_eq!(
            (s, v["error"]["campo"].as_str()),
            (StatusCode::UNPROCESSABLE_ENTITY, Some("contenido"))
        );
    }
    // Cuerpos y parámetros mal formados: nunca un 500.
    let (s, _) = m
        .como(
            &m.ana.0,
            Method::POST,
            &ruta,
            Some(json!({"contenido": "x", "extra": 1})),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = m
        .como(&m.ana.0, Method::POST, &ruta, Some(json!({"contenido": 5})))
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = m
        .como(&m.ana.0, Method::GET, "conversaciones/no-es-un-uuid", None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = m
        .como(&m.ana.0, Method::GET, "conversaciones?linea=x", None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = m
        .como(&m.ana.0, Method::GET, "conversaciones?limite=-1", None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = m
        .como(&m.ana.0, Method::GET, "conversaciones?limite=99999", None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "fuera de u16 es 400");
    let (s, p) = m
        .como(&m.ana.0, Method::GET, "conversaciones?limite=60000", None)
        .await;
    assert_eq!(
        (s, p["datos"].as_array().unwrap().len() <= 100),
        (StatusCode::OK, true),
        "se acota a 100"
    );
    let (s, p) = m
        .como(&m.ana.0, Method::GET, "conversaciones?limite=0", None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["datos"].as_array().unwrap().len(), 1, "el límite se acota a 1");
    // Un contacto con teléfonos e ids hostiles: se rechazan y no se guarda nada.
    for (tel, id) in [
        ("'; DROP TABLE x; --", externo()),
        ("5198765", externo()),
        ("+51 abc", externo()),
        ("+51987654321", "con espacio".to_owned()),
        ("+51987654321", "ñ".repeat(10)),
    ] {
        let (s, v) = m.entrante(tel, &id, None).await;
        assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{tel} {id}: {v}");
    }
    assert_eq!(
        m.contar("mensajes", "autor_tipo = 'contacto'").await,
        1,
        "solo el del chat de la prueba"
    );
}

/// Una base aparte (la crea y la borra la prueba), migrada hasta la 0001 de chats, con un mensaje en cada número de dos chats
/// «viejos»; aplica la 0002 y devuelve, por mensaje, si su `canal_id` quedó igual al de su chat; si el mismo `id_externo` entra en
/// otro número (debe poder) y en el mismo (no); y si la seguridad por fila quedó forzada.
async fn aplicar_la_0002_a_mensajes_viejos(url_dueno: &str) -> (Vec<bool>, bool, Option<String>, bool) {
    use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
    use std::str::FromStr;
    let nombre = format!("crm_mig0002_{}", &Uuid::new_v4().simple().to_string()[..12]);
    let general = plataforma::bd::conectar(url_dueno, 1).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {nombre}")))
        .execute(&general)
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(PgConnectOptions::from_str(url_dueno).unwrap().database(&nombre))
        .await
        .unwrap();
    let resultado = async {
        plataforma::bd::migrar(&pool, empresas_outbound::migraciones(), empresas_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar(&pool, usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA).await.unwrap();
        plataforma::bd::migrar(&pool, contactos_outbound::migraciones(), contactos_outbound::ESQUEMA).await.unwrap();
        let mut hasta_la_0001 = conversaciones_outbound::migraciones();
        hasta_la_0001.create_schema(conversaciones_outbound::ESQUEMA);
        hasta_la_0001.dangerous_set_table_name(format!("{}._sqlx_migrations", conversaciones_outbound::ESQUEMA));
        hasta_la_0001.run_to(1, &pool).await.unwrap();
        let empresa: Uuid = sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Vieja', 'vieja-chats') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
        let (canal1, canal2, chat1, chat2) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        let contacto: Uuid = sqlx::query_scalar("INSERT INTO contactos.contactos (empresa_id) VALUES ($1) RETURNING id")
            .bind(empresa)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        for (canal, chat) in [(canal1, chat1), (canal2, chat2)] {
            sqlx::query("INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo) VALUES ($1, $2, 'whatsapp', 'N', $3)")
                .bind(canal).bind(empresa).bind(format!("ext-{canal}"))
                .execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO conversaciones.conversaciones (id, empresa_id, contacto_id, canal_id) VALUES ($1, $2, $3, $4)")
                .bind(chat).bind(empresa).bind(contacto).bind(canal)
                .execute(&mut *tx).await.unwrap();
        }
        for (chat, externo) in [(chat1, Some("a")), (chat1, None), (chat2, Some("b"))] {
            sqlx::query("INSERT INTO conversaciones.mensajes (empresa_id, conversacion_id, autor_tipo, tipo, contenido, id_externo) VALUES ($1, $2, 'contacto', 'texto', 'x', $3)")
                .bind(empresa).bind(chat).bind(externo)
                .execute(&mut *tx).await.unwrap();
        }
        tx.commit().await.unwrap();
        plataforma::bd::migrar(&pool, conversaciones_outbound::migraciones(), conversaciones_outbound::ESQUEMA).await.unwrap();
        let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
        let iguales: Vec<bool> = sqlx::query_scalar(
            "SELECT m.canal_id = c.canal_id FROM conversaciones.mensajes m
             JOIN conversaciones.conversaciones c ON c.empresa_id = m.empresa_id AND c.id = m.conversacion_id
             ORDER BY m.id_externo NULLS FIRST",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        // El mismo id de otro número entra; el del mismo número, no.
        let insertar = |chat: Uuid, canal: Uuid, externo: &'static str| {
            let pool = pool.clone();
            async move {
                let mut tx = transaccion_de(&pool, EmpresaId::desde(empresa)).await.unwrap();
                let r = sqlx::query("INSERT INTO conversaciones.mensajes (empresa_id, conversacion_id, canal_id, autor_tipo, tipo, contenido, id_externo) VALUES ($1, $2, $3, 'contacto', 'texto', 'x', $4)")
                    .bind(empresa).bind(chat).bind(canal).bind(externo)
                    .execute(&mut *tx).await;
                let c = codigo(r);
                tx.rollback().await.unwrap();
                c
            }
        };
        let en_otro_numero = insertar(chat2, canal2, "a").await;
        let en_el_mismo = insertar(chat1, canal1, "a").await;
        let forzadas: bool = sqlx::query_scalar(
            "SELECT bool_and(relforcerowsecurity) FROM pg_class
             WHERE oid IN ('conversaciones.conversaciones'::regclass, 'conversaciones.mensajes'::regclass)",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        (iguales, en_otro_numero.is_none(), en_el_mismo, forzadas)
    }
    .await;
    pool.close().await;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DROP DATABASE {nombre} WITH (FORCE)"
    )))
    .execute(&general)
    .await
    .unwrap();
    general.close().await;
    resultado
}

#[tokio::test]
async fn la_migracion_0002_rellena_el_numero_de_los_mensajes_viejos_y_hace_el_id_externo_unico_por_numero() {
    // Aceptación: 017-A46
    let Ok(url_dueno) = std::env::var("TEST_DATABASE_URL_MIGRACIONES") else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "EXIGIR_BD=1 exige la base de prueba"
        );
        return;
    };
    let (iguales, en_otro_numero, en_el_mismo, forzadas) =
        aplicar_la_0002_a_mensajes_viejos(&url_dueno).await;
    assert_eq!(
        iguales,
        vec![true, true, true],
        "cada mensaje toma el número de su chat"
    );
    assert!(en_otro_numero, "el mismo id externo entra en otro número");
    assert_eq!(en_el_mismo.as_deref(), Some("23505"), "y en el mismo número no");
    assert!(
        forzadas,
        "la 0002 dejó sin FORCE la seguridad por fila de alguna tabla"
    );
}
