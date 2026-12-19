//! Las rutas HTTP de eventos (spec 020, T6) con la app completa y PostgreSQL de verdad, unidas a ventas: crear un evento, inscribir
//! (cada persona paga, aclarado 17), pagar la separación con una captura, que al validarla se confirme la inscripción en la misma
//! transacción (020-V12), la puerta con deuda y deshacer, sin cupo, y las vistas de pagos. Las pruebas de seguridad llevan
//! `// Seguridad:`.
//!
//! Necesitan la base de prueba (`TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`); sin ella se saltan, salvo con
//! `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`).
#![allow(clippy::unwrap_used)]

mod comun;
mod comun_fase5;

use axum::Router;
use axum::http::{Method, StatusCode};
use comun::pedir_como;
use comun_fase5::{Equipo, PNG, app_con_capturas, crudo, equipo};
use kernel::EmpresaId;
use plataforma::bd::transaccion_de;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// Un contacto nuevo de la empresa, sembrado con SQL (los contactos son de otro módulo).
async fn contacto(pool: &PgPool, e: &Equipo, nombre: &str) -> Uuid {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, $2) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(nombre)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// El pedido de un ítem, leído con SQL (la API lo crea dentro de la inscripción y no lo devuelve).
async fn pedido_de(pool: &PgPool, e: &Equipo, item: &str) -> Uuid {
    let empresa = EmpresaId::desde(e.empresa.parse().unwrap());
    let mut tx = transaccion_de(pool, empresa).await.unwrap();
    let id =
        sqlx::query_scalar("SELECT pedido_id FROM ventas.pedido_items WHERE empresa_id = $1 AND id = $2")
            .bind(empresa.valor())
            .bind(item.parse::<Uuid>().unwrap())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Gerencia crea el «Taller de liderazgo» de S/ 280, con separación del 50 % y 2 cupos, dentro de 30 días.
async fn taller(app: &Router, e: &Equipo) -> Value {
    let inicia = time::OffsetDateTime::now_utc() + time::Duration::days(30);
    let cuerpo = json!({
        "marca_id": e.marca, "nombre": "Taller de liderazgo", "precio_centimos": 28000, "moneda": "PEN",
        "porcentaje_separacion": 50,
        "fecha": {"inicia_en": inicia.format(&time::format_description::well_known::Rfc3339).unwrap(),
                  "modalidad": "presencial", "lugar": "Lima", "cupos": 2}
    });
    let ruta = format!("/v1/empresas/{}/eventos", e.empresa);
    let (s, ev, _) = pedir_como(app, Some(&e.gerencia), Method::POST, &ruta, Some(cuerpo)).await;
    assert_eq!(s, StatusCode::CREATED, "{ev}");
    ev
}

#[tokio::test]
async fn crear_inscribir_pagar_validar_y_la_puerta_con_deuda() {
    // Aceptación: 020-V12
    // Aceptación: 020-H2
    // Seguridad: lo ajeno es 404 y sin el permiso es 403
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ev = taller(&app, &e).await;
    let producto = ev["producto_id"].as_str().unwrap().to_owned();
    let fecha = ev["fechas"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        ev["estado"], "a_la_venta",
        "un evento nuevo ya admite inscripciones (aclarado 19)"
    );
    assert_eq!(ev["recordatorios"].as_array().unwrap().len(), 3);
    assert_eq!(
        ev["recordatorios"][0]["sin_plantilla"], true,
        "sin plantillas aún (aclarado 18)"
    );

    // Inscribir a Ana con un acompañante: el pedido cobra a las dos personas.
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": ana, "acompanantes": 1});
    let (s, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{ins}");
    assert_eq!(ins["codigo"], "TAL-0001");
    assert_eq!(ins["estado"], "registrada");
    let item = ins["pedido_item_id"].as_str().unwrap().to_owned();
    let pedido = pedido_de(&pool, &e, &item).await;

    // Con los 2 cupos ocupados, otra persona no entra.
    let luis = contacto(&pool, &e, "Luis Rojas").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": luis, "acompanantes": 0});
    let (s, err, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo.clone()),
    )
    .await;
    assert_eq!(
        (s, err["error"]["codigo"].clone()),
        (StatusCode::CONFLICT, json!("sin_cupo")),
        "{err}"
    );
    // Marketing no inscribe.
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.marketing),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Paga la separación (la mitad de S/ 560) con una captura y Atención la valida: la inscripción queda confirmada.
    let ruta = format!("{base}/pedidos/{pedido}/pagos?via=yape&monto_centimos=28000&operacion=OP-E1");
    let (s, _, bytes) = crudo(
        &app,
        Some(&e.atencion),
        Method::POST,
        &ruta,
        Some("image/png"),
        PNG.to_vec(),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{}", String::from_utf8_lossy(&bytes));
    let pago: Value = serde_json::from_slice(&bytes).unwrap();
    let id_pago = pago["id"].as_str().unwrap();
    let (s, revisado, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/pagos/{id_pago}/revision"),
        Some(json!({"decision": "aprobar"})),
    )
    .await;
    assert_eq!(
        (s, revisado["pedido_confirmado"].clone()),
        (StatusCode::OK, json!(true)),
        "{revisado}"
    );
    let (s, lista, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/eventos/{producto}/inscripciones"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{lista}");
    let fila = &lista["inscripciones"][0];
    assert_eq!(
        fila["estado"], "confirmada",
        "el pago aprobado confirma la inscripción"
    );
    assert_eq!(
        fila["cobro"]["total_centimos"], 56000,
        "cada persona paga (aclarado 17)"
    );
    assert_eq!(fila["cobro"]["saldo_centimos"], 28000);
    assert_eq!(fila["cobro"]["estado"], "parcial");

    // En la puerta: pasa pero debe; la segunda lectura dice «ya ingresó»; se puede deshacer.
    let checkin = format!("{base}/eventos/{producto}/check-in");
    let (s, r, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &checkin,
        Some(json!({"codigo": "tal 1"})),
    )
    .await;
    assert_eq!(
        (s, r["resultado"].clone(), r["deuda_centimos"].clone()),
        (StatusCode::OK, json!("debe"), json!(28000)),
        "{r}"
    );
    let (_, r, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &checkin,
        Some(json!({"codigo": "TAL-0001"})),
    )
    .await;
    assert_eq!(r["resultado"], "ya-ingreso");
    let inscripcion = r["inscripcion"]["id"].as_str().unwrap().to_owned();
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::DELETE,
        &format!("{base}/inscripciones/{inscripcion}/llegada"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);

    // En la puerta se encuentra a la persona por su nombre, sin tildes ni mayúsculas.
    let (s, puerta, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/eventos/{producto}/puerta?buscar=ana"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{puerta}");
    assert_eq!(
        puerta["inscripciones"][0]["contacto"]["nombre"], "Ana Paredes",
        "{puerta}"
    );
    assert_eq!(puerta["esperados"], 2, "Ana y su acompañante");
    // La pantalla de Eventos: los próximos, con su embudo (calculado) y sus 3 recordatorios.
    let (s, lista, _) = pedir_como(
        &app,
        Some(&e.gerencia),
        Method::GET,
        &format!("{base}/eventos?periodo=proximos"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{lista}");
    let este = lista["eventos"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["producto_id"] == producto.as_str())
        .unwrap();
    assert_eq!(
        (
            este["embudo"]["registrados"].clone(),
            este["embudo"]["confirmados"].clone()
        ),
        (json!(1), json!(1)),
        "{este}"
    );
    assert_eq!(este["recordatorios"].as_array().unwrap().len(), 3);
    // Las vistas de pagos.
    let (s, conf, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/pagos/confirmados"),
        None,
    )
    .await;
    assert_eq!(
        (s, conf["pagos"][0]["pago_id"].clone()),
        (StatusCode::OK, json!(id_pago)),
        "{conf}"
    );
    let (s, cob, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/cobranza?etapa=parcial"),
        None,
    )
    .await;
    assert_eq!(
        (s, cob["cobranza"].as_array().unwrap().len()),
        (StatusCode::OK, 1),
        "{cob}"
    );
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/cobranza?etapa=otra"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    // Desde otra empresa, el evento no existe.
    let otra = equipo(&app).await;
    let (s, _, _) = pedir_como(
        &app,
        Some(&otra.gerencia),
        Method::GET,
        &format!("/v1/empresas/{}/eventos/{producto}", otra.empresa),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn anular_el_pedido_cancela_la_inscripcion_y_libera_el_cupo() {
    let Some((app, pool)) = app_con_capturas().await else {
        return;
    };
    let e = equipo(&app).await;
    let base = format!("/v1/empresas/{}", e.empresa);
    let ev = taller(&app, &e).await;
    let producto = ev["producto_id"].as_str().unwrap().to_owned();
    let fecha = ev["fechas"][0]["id"].as_str().unwrap().to_owned();
    let ana = contacto(&pool, &e, "Ana Paredes").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": ana, "acompanantes": 1});
    let (_, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    let pedido = pedido_de(&pool, &e, ins["pedido_item_id"].as_str().unwrap()).await;
    let (s, _, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/pedidos/{pedido}/anulacion"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, lista, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::GET,
        &format!("{base}/eventos/{producto}/inscripciones"),
        None,
    )
    .await;
    assert_eq!(
        lista["inscripciones"][0]["estado"], "cancelada",
        "anular el pedido cancela su inscripción: {lista}"
    );
    // El cupo quedó libre: otra persona entra.
    let luis = contacto(&pool, &e, "Luis Rojas").await;
    let cuerpo = json!({"fecha_id": fecha, "contacto_id": luis, "acompanantes": 1});
    let (s, ins, _) = pedir_como(
        &app,
        Some(&e.atencion),
        Method::POST,
        &format!("{base}/inscripciones"),
        Some(cuerpo),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{ins}");
}
