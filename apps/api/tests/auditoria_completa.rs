//! La auditoría de una empresa muestra lo de TODOS los módulos (issue #132): `GET …/auditoria` lee cada tabla `auditoria` de la base, y los
//! cambios de una marca dejan su fila en la misma transacción (013-R9 y 013-R10). Necesita la base de prueba, como `auditoria.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::{agregar, app, correo, crear_empresa, pedir_como};
use empresas_application::ports::outbound::GuardarMarca;
use empresas_domain::NuevaMarca;
use empresas_outbound::EscrituraMarcasPg;
use kernel::{Autor, EmpresaId};
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};

/// Una empresa con su Administradora: el id de la empresa, el de la persona y su token.
async fn empresa_con_rosa(app: &Router) -> (String, String, String) {
    let empresa = crear_empresa(app).await["id"].as_str().unwrap().to_owned();
    let rosa = correo("rosa");
    let id = agregar(app, &empresa, &rosa, "Administrador").await;
    (empresa, id, format!("persona:{rosa}"))
}

/// Pide como esa persona y devuelve el cuerpo; el estado tiene que ser el esperado.
async fn como(
    app: &Router,
    token: &str,
    m: Method,
    ruta: &str,
    cuerpo: Option<Value>,
    estado: StatusCode,
) -> Value {
    let (s, c, _) = pedir_como(app, Some(token), m, ruta, cuerpo).await;
    assert_eq!(s, estado, "{ruta}: {c}");
    c
}

/// Los renglones de la pantalla de Auditoría, del más nuevo al más viejo.
async fn renglones(app: &Router, token: &str, empresa: &str) -> Vec<Value> {
    let ruta = format!("/v1/empresas/{empresa}/auditoria?limite=100");
    let c = como(app, token, Method::GET, &ruta, None, StatusCode::OK).await;
    c["datos"].as_array().unwrap().clone()
}

// Aceptación: 013-R10
// Seguridad: la prueba busca las tablas en la base, no en una lista: un módulo nuevo que no se lea la hace fallar.
#[tokio::test]
async fn la_auditoria_muestra_lo_de_todos_los_modulos_que_la_guardan() {
    let Some((app, pool)) = app().await else { return };
    let (empresa, _, rosa) = empresa_con_rosa(&app).await;
    let (ajena, _, _) = empresa_con_rosa(&app).await;
    let esquemas: Vec<String> = sqlx::query_scalar(
        "SELECT table_schema::text FROM information_schema.tables WHERE table_name = 'auditoria' ORDER BY 1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(esquemas.len() >= 13, "{esquemas:?}");
    for (de, marca) in [(&empresa, "propia"), (&ajena, "ajena")] {
        let id = EmpresaId::desde(de.parse().unwrap());
        let mut tx = transaccion_de(&pool, id).await.unwrap();
        for e in &esquemas {
            let sql = format!(
                "INSERT INTO {e}.auditoria (empresa_id, actor_tipo, accion, entidad, resultado)
                 VALUES ($1, 'sistema', $2, 'prueba', 'hecho')"
            );
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(id.valor())
                .bind(format!("{marca}_{e}"))
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    }
    let mut vistas: Vec<String> = renglones(&app, &rosa, &empresa)
        .await
        .iter()
        .filter(|r| r["entidad"] == "prueba")
        .map(|r| r["accion"].as_str().unwrap().to_owned())
        .collect();
    vistas.sort();
    let esperadas: Vec<String> = esquemas.iter().map(|e| format!("propia_{e}")).collect();
    assert_eq!(
        vistas, esperadas,
        "cada módulo una vez, y nada de la otra empresa"
    );
}

// Aceptación: 013-R9
#[tokio::test]
async fn cada_cambio_de_una_marca_deja_su_fila_con_quien_lo_hizo_y_lo_que_cambio() {
    let Some((app, _)) = app().await else { return };
    let (empresa, rosa_id, rosa) = empresa_con_rosa(&app).await;
    let marcas = format!("/v1/empresas/{empresa}/marcas");
    let nueva = json!({"nombre": "Kelin", "nombre_corto": "Kelin", "color": "#f0a0ff"});
    let m = como(
        &app,
        &rosa,
        Method::POST,
        &marcas,
        Some(nueva.clone()),
        StatusCode::CREATED,
    )
    .await;
    // Un nombre repetido no se guarda, así que tampoco se anota.
    como(
        &app,
        &rosa,
        Method::POST,
        &marcas,
        Some(nueva),
        StatusCode::CONFLICT,
    )
    .await;
    let una = format!("{marcas}/{}", m["id"].as_str().unwrap());
    let azul = |v: i32| Some(json!({"version": v, "color": "#1a3c6e"}));
    como(&app, &rosa, Method::PATCH, &una, azul(1), StatusCode::OK).await;
    // El mismo color otra vez y archivar dos veces: lo segundo no cambia nada.
    como(&app, &rosa, Method::PATCH, &una, azul(2), StatusCode::OK).await;
    como(&app, &rosa, Method::PATCH, &una, azul(1), StatusCode::CONFLICT).await;
    for accion in ["archivar", "archivar", "activar"] {
        como(
            &app,
            &rosa,
            Method::POST,
            &format!("{una}/{accion}"),
            None,
            StatusCode::OK,
        )
        .await;
    }
    let filas: Vec<Value> = renglones(&app, &rosa, &empresa)
        .await
        .into_iter()
        .filter(|r| r["entidad"] == "marca")
        .rev()
        .collect();
    let acciones: Vec<&str> = filas.iter().map(|f| f["accion"].as_str().unwrap()).collect();
    assert_eq!(acciones, ["crear", "editar", "archivar", "activar"]);
    for f in &filas {
        assert_eq!(f["entidad_id"], m["id"]);
        assert_eq!(f["usuario_id"], rosa_id.as_str());
        assert_eq!(
            (&f["actor_tipo"], &f["resultado"]),
            (&json!("equipo"), &json!("hecho"))
        );
    }
    assert_eq!(filas[0]["cambios"]["antes"], Value::Null);
    assert_eq!(filas[0]["cambios"]["despues"]["nombre"], "Kelin");
    let solo_color = &filas[1]["cambios"];
    assert_eq!(
        solo_color["despues"],
        json!({"color": m_color("#1a3c6e")}),
        "solo lo que cambió"
    );
    assert_eq!(
        filas[2]["cambios"],
        json!({"antes": {"estado": "activa"}, "despues": {"estado": "archivada"}})
    );
}

/// El color como lo guarda el dominio.
fn m_color(c: &str) -> String {
    empresas_domain::ColorMarca::nuevo(c)
        .unwrap()
        .como_texto()
        .to_owned()
}

// Aceptación: 013-R9
#[tokio::test]
async fn si_la_fila_de_auditoria_falla_la_marca_no_se_guarda() {
    let Some((app, pool)) = app().await else { return };
    let (empresa, rosa_id, _) = empresa_con_rosa(&app).await;
    let id = EmpresaId::desde(empresa.parse().unwrap());
    let autor = Autor::ia(kernel::UsuarioId::desde(rosa_id.parse().unwrap()), "prueba").unwrap();
    let marca = NuevaMarca::validar("Fantasma", "Fantasma", "#c8102e", None, None).unwrap();
    // Un id de pedido más largo que lo que admite la tabla: la marca es válida, pero su fila de auditoría no entra.
    let id_largo = "x".repeat(plataforma::auditoria::MAXIMO_ID_PEDIDO + 1);
    let r = plataforma::auditoria::con_id_de_pedido(id_largo, async {
        EscrituraMarcasPg::nuevo(pool.clone())
            .crear(&autor, id, &marca)
            .await
    })
    .await;
    assert!(r.is_err(), "si la fila falla, el cambio falla");
    let mut tx = transaccion_de(&pool, id).await.unwrap();
    let hay: i64 = sqlx::query_scalar("SELECT count(*) FROM empresas.marcas WHERE nombre = 'Fantasma'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(hay, 0);
}
