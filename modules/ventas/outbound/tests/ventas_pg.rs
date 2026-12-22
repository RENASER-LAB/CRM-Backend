//! Integración de ventas contra PostgreSQL 18 de prueba (`scripts/bd-prueba.sh`): los comandos con los adaptadores reales, la
//! concurrencia (operaciones externas repetidas y reembolsos a la vez), el enganche que falla y las restricciones de las tablas.
//!
//! Necesitan `TEST_DATABASE_URL` (crm_app) y `TEST_DATABASE_URL_MIGRACIONES` (dueño de las tablas). Sin ellas se saltan,
//! salvo con `EXIGIR_BD=1` (lo pone `scripts/verificar.sh`), que las hace fallar: así no pasan en silencio sin correr.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, Permiso};
use plataforma::bd;
use sqlx::{AssertSqlSafe, PgConnection};
use std::sync::atomic::{AtomicUsize, Ordering};
use uuid::Uuid;
use ventas_api::{
    ConsultaVentas, ItemNuevo, PedidoId, PreguntaDeCobro, ProductoId, ReembolsoId, ReembolsoPorAprobar,
};
use ventas_application::ports::outbound::{ErrorGuardar, LeerComprobantes, Objetivo, ResolverPedido};
use ventas_application::{
    ComandosVentas, DatosEnlace, DatosPago, DatosPedido, DatosProducto, DatosReembolso, ErrorServicioVentas,
    MontoDelEnlace, Revision,
};
use ventas_domain::ErrorVentas;
use ventas_outbound::{AlCambiarPedido, CambioDePedido, EscrituraVentasPg, LecturaVentasPg, TipoDeCambio};

/// Crea un producto de S/ 280 a la venta con el servicio.
async fn producto(s: &impl ComandosVentas, e: &Entorno) -> ProductoId {
    let actor = actor(e, 2, &TODOS);
    let datos = DatosProducto {
        marca_id: e.marca,
        responsable_id: Some(e.personas[2]),
        nombre: "Retiro de diciembre".into(),
        tipo: "evento".into(),
        precio_centimos: 28_000,
        moneda: "PEN".into(),
    };
    let p = s.crear_producto(&actor, e.empresa, datos).await.unwrap();
    s.cambiar_estado_producto(&actor, e.empresa, p.id, "a_la_venta")
        .await
        .unwrap();
    p.id
}

/// Crea un pedido de un ítem del producto, con la oportunidad del entorno.
async fn pedido(
    s: &impl ComandosVentas,
    e: &Entorno,
    producto: ProductoId,
) -> ventas_application::PedidoVista {
    let datos = DatosPedido {
        contacto_id: e.contacto,
        oportunidad_id: Some(kernel::OportunidadId::desde(e.oportunidad)),
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto,
            cantidad: 1,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    };
    s.crear_pedido(&actor(e, 2, &TODOS), e.empresa, datos)
        .await
        .unwrap()
}

fn captura(monto: i64, operacion: Option<&str>, comprobante: Option<Uuid>) -> DatosPago {
    DatosPago {
        via: "yape".into(),
        monto_centimos: monto,
        id_externo: operacion.map(Into::into),
        comprobante_id: comprobante,
        enlace_pago_id: None,
    }
}

/// Cuántas filas de auditoría de la empresa tienen esa acción y entidad.
async fn auditadas(b: &Bases, e: &Entorno, accion: &str, entidad: &str) -> i64 {
    contar(
        b,
        e.empresa,
        &format!("SELECT count(*) FROM ventas.auditoria WHERE accion = '{accion}' AND entidad = '{entidad}'"),
    )
    .await
}

#[tokio::test]
async fn crear_pedido_registrar_el_pago_con_captura_y_validarlo_queda_guardado_y_auditado() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, Some(50)));
    let producto = producto(&s, &e).await;
    let pedido = pedido(&s, &e, producto).await;
    assert_eq!((pedido.total_centimos, pedido.estado), (28_000, "abierto"));
    let atencion = actor(&e, 2, &TODOS);
    let pago = s
        .registrar_pago(
            &atencion,
            e.empresa,
            pedido.id,
            captura(14_000, Some("OP-1"), Some(e.archivo)),
        )
        .await
        .unwrap();
    assert_eq!(pago.estado, "por_revisar");
    let revisado = s
        .revisar_pago(&atencion, e.empresa, pago.id, Revision::Aprobar)
        .await
        .unwrap();
    assert!(
        revisado.pedido_confirmado,
        "14 000 de 28 000 es la separación del 50 %"
    );
    let estado: String = contar_texto(
        &b,
        &e,
        &format!(
            "SELECT estado FROM ventas.pedidos WHERE id = '{}'",
            pedido.id.valor()
        ),
    )
    .await;
    assert_eq!(estado, "confirmado");
    let precio = contar_texto(
        &b,
        &e,
        &format!(
            "SELECT precio::text FROM ventas.productos WHERE id = '{}'",
            producto.valor()
        ),
    )
    .await;
    assert_eq!(precio, "280.00", "los céntimos vuelven como numeric(12,2) exacto");
    for (accion, entidad) in [
        ("crear", "producto"),
        ("crear", "pedido"),
        ("crear", "pago"),
        ("aprobar", "pago"),
        ("confirmar", "pedido"),
    ] {
        assert_eq!(auditadas(&b, &e, accion, entidad).await, 1, "{accion} {entidad}");
    }
    let revisor: Option<Uuid> = sqlx::query_scalar("SELECT revisado_por FROM ventas.pagos WHERE id = $1")
        .bind(pago.id.valor())
        .fetch_one(&mut *bd::transaccion_de(&b.app, e.empresa).await.unwrap())
        .await
        .unwrap();
    assert_eq!(revisor, Some(e.personas[2].valor()), "queda quién revisó");
}

#[tokio::test]
async fn rechazar_una_captura_no_confirma_el_pedido_y_queda_auditado() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, Some(50)));
    let pedido = pedido(&s, &e, producto(&s, &e).await).await;
    let atencion = actor(&e, 2, &TODOS);
    let pago = s
        .registrar_pago(&atencion, e.empresa, pedido.id, captura(28_000, None, None))
        .await
        .unwrap();
    let r = s
        .revisar_pago(&atencion, e.empresa, pago.id, Revision::Rechazar)
        .await
        .unwrap();
    assert_eq!((r.estado, r.pedido_confirmado), ("rechazado", false));
    assert_eq!(auditadas(&b, &e, "rechazar", "pago").await, 1);
    let estado = contar_texto(
        &b,
        &e,
        &format!(
            "SELECT estado FROM ventas.pedidos WHERE id = '{}'",
            pedido.id.valor()
        ),
    )
    .await;
    assert_eq!(estado, "abierto");
}

#[tokio::test]
async fn el_enlace_y_la_anulacion_se_guardan_y_se_auditan() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, None));
    let pedido = pedido(&s, &e, producto(&s, &e).await).await;
    let atencion = actor(&e, 2, &TODOS);
    let datos = DatosEnlace {
        monto: MontoDelEnlace::Total,
        url: "https://pago.example/abc".into(),
        enviado: true,
        vence_en: None,
    };
    let enlace = s
        .registrar_enlace(&atencion, e.empresa, pedido.id, datos)
        .await
        .unwrap();
    assert_eq!(enlace.monto_centimos, 28_000);
    let enviado = contar(
        &b,
        e.empresa,
        "SELECT count(*) FROM ventas.enlaces_pago WHERE enviado_en IS NOT NULL",
    )
    .await;
    assert_eq!(enviado, 1);
    s.anular_pedido(&atencion, e.empresa, pedido.id).await.unwrap();
    assert_eq!(auditadas(&b, &e, "anular", "pedido").await, 1);
    assert_eq!(auditadas(&b, &e, "crear", "enlace_pago").await, 1);
    assert!(
        s.anular_pedido(&atencion, e.empresa, pedido.id).await.is_err(),
        "ya anulado"
    );
}

#[tokio::test]
async fn un_pedido_con_un_producto_de_otra_empresa_no_deja_nada_a_medias() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (a, otra) = (entorno(&b).await, entorno(&b).await);
    let s = servicio(&b, None);
    let ajeno = producto(&s, &otra).await;
    let datos = DatosPedido {
        contacto_id: a.contacto,
        oportunidad_id: None,
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto: ajeno,
            cantidad: 1,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    };
    let r = s.crear_pedido(&actor(&a, 2, &TODOS), a.empresa, datos).await;
    assert_eq!(r.unwrap_err(), ErrorServicioVentas::NoExiste("el producto"));
    assert_eq!(
        contar(&b, a.empresa, "SELECT count(*) FROM ventas.pedidos").await,
        0
    );
}

/// Un enganche que cuenta cuántas veces lo llamaron y falla cuando se le pide.
struct Enganche {
    /// La persona que debe figurar como autora del cambio.
    esperado: kernel::UsuarioId,
    fallar: bool,
    llamadas: AtomicUsize,
}

impl AlCambiarPedido for Enganche {
    /// Anota la llamada y, si debe, falla para que se deshaga todo.
    async fn al_cambiar(&self, _: &mut PgConnection, c: &CambioDePedido) -> Result<(), ErrorGuardar> {
        if c.tipo == TipoDeCambio::PagoAprobado {
            assert_eq!(c.items.len(), 1, "el enganche recibe los ítems del pedido");
            assert_eq!(
                c.autor.usuario(),
                Some(self.esperado),
                "el enganche recibe quién aprobó el pago"
            );
            self.llamadas.fetch_add(1, Ordering::SeqCst);
            if self.fallar {
                return Err(ErrorAlmacen::NoDisponible.into());
            }
        }
        Ok(())
    }
}

#[tokio::test]
async fn el_enganche_corre_dentro_de_la_transaccion_y_si_falla_se_deshace_todo() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let e = entorno(&b).await;
    let sano = servicio(&b, Some(50));
    let pedido = pedido(&sano, &e, producto(&sano, &e).await).await;
    let atencion = actor(&e, 2, &TODOS);
    let pago = sano
        .registrar_pago(&atencion, e.empresa, pedido.id, captura(14_000, None, None))
        .await
        .unwrap();

    let roto = servicio_con(
        &b,
        Enganche {
            esperado: e.personas[2],
            fallar: true,
            llamadas: AtomicUsize::new(0),
        },
        Some(50),
    );
    let r = roto
        .revisar_pago(&atencion, e.empresa, pago.id, Revision::Aprobar)
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::Almacen(ErrorAlmacen::NoDisponible)
    );
    let estado = contar_texto(
        &b,
        &e,
        &format!("SELECT estado FROM ventas.pagos WHERE id = '{}'", pago.id.valor()),
    )
    .await;
    assert_eq!(estado, "por_revisar", "el pago no quedó aprobado");
    let pedido_estado = contar_texto(
        &b,
        &e,
        &format!(
            "SELECT estado FROM ventas.pedidos WHERE id = '{}'",
            pedido.id.valor()
        ),
    )
    .await;
    assert_eq!(pedido_estado, "abierto", "ni el pedido confirmado");
    assert_eq!(auditadas(&b, &e, "aprobar", "pago").await, 0, "ni su auditoría");

    let bueno = servicio_con(
        &b,
        Enganche {
            esperado: e.personas[2],
            fallar: false,
            llamadas: AtomicUsize::new(0),
        },
        Some(50),
    );
    bueno
        .revisar_pago(&atencion, e.empresa, pago.id, Revision::Aprobar)
        .await
        .unwrap();
    assert_eq!(auditadas(&b, &e, "aprobar", "pago").await, 1);
}

#[tokio::test]
async fn la_misma_operacion_externa_no_se_registra_dos_veces_tampoco_a_la_vez_en_dos_pedidos() {
    // Aceptación: 020-V9
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, None));
    let producto = producto(&s, &e).await;
    let atencion = actor(&e, 2, &TODOS);
    for ronda in 0..5 {
        let (p1, p2) = (pedido(&s, &e, producto).await, pedido(&s, &e, producto).await);
        let operacion = format!("OP-{ronda}");
        let (r1, r2) = tokio::join!(
            s.registrar_pago(&atencion, e.empresa, p1.id, captura(100, Some(&operacion), None)),
            s.registrar_pago(&atencion, e.empresa, p2.id, captura(100, Some(&operacion), None)),
        );
        let resultados = [r1.map(|_| ()), r2.map(|_| ())];
        assert_eq!(
            resultados.iter().filter(|r| r.is_ok()).count(),
            1,
            "ronda {ronda}: {resultados:?}"
        );
        assert!(
            resultados
                .iter()
                .any(|r| matches!(r, Err(ErrorServicioVentas::OperacionRepetida))),
            "ronda {ronda}"
        );
    }
    let guardados = contar(
        &b,
        e.empresa,
        "SELECT count(*) FROM ventas.pagos WHERE id_externo LIKE 'OP-%'",
    )
    .await;
    assert_eq!(guardados, 5, "una sola vez cada operación");
    let sin_numero_dos_veces = {
        let p = pedido(&s, &e, producto).await;
        let a = s
            .registrar_pago(&atencion, e.empresa, p.id, captura(100, None, None))
            .await;
        let c = s
            .registrar_pago(&atencion, e.empresa, p.id, captura(100, None, None))
            .await;
        a.is_ok() && c.is_ok()
    };
    assert!(
        sin_numero_dos_veces,
        "un pago sin número de operación no es una operación externa: se puede repetir"
    );
}

/// Un pedido con un pago de S/ 280 aprobado, listo para reembolsar.
async fn pago_aprobado(s: &impl ComandosVentas, e: &Entorno) -> (PedidoId, ventas_api::PagoId) {
    let atencion = actor(e, 2, &TODOS);
    let pedido = pedido(s, e, producto(s, e).await).await;
    let pago = s
        .registrar_pago(&atencion, e.empresa, pedido.id, captura(28_000, None, None))
        .await
        .unwrap();
    s.revisar_pago(&atencion, e.empresa, pago.id, Revision::Aprobar)
        .await
        .unwrap();
    (pedido.id, pago.id)
}

#[tokio::test]
async fn el_reembolso_lo_registra_una_persona_y_lo_aprueba_otra_con_permiso() {
    // Aceptación: 020-V10
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, None));
    let (_, pago) = pago_aprobado(&s, &e).await;
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar, Permiso::ReembolsosAprobar]);
    let aprueba = actor(&e, 1, &[Permiso::ReembolsosAprobar]);
    let sin_permiso = actor(&e, 2, &[Permiso::PagosValidar]);
    let datos = DatosReembolso {
        monto_centimos: 28_000,
        motivo: "Pagó dos veces".into(),
    };
    assert_eq!(
        s.registrar_reembolso(&sin_permiso, e.empresa, pago, datos.clone())
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    let r = s
        .registrar_reembolso(&pide, e.empresa, pago, datos)
        .await
        .unwrap();
    let propio = s.aprobar_reembolso(&pide, e.empresa, r.id).await.unwrap_err();
    assert_eq!(
        propio,
        ErrorServicioVentas::Dominio(ErrorVentas::AprobadorEsSolicitante)
    );
    assert!(
        s.aprobar_reembolso(&aprueba, e.empresa, r.id)
            .await
            .unwrap()
            .aprobado
    );
    let quien: (Uuid, Uuid) =
        sqlx::query_as("SELECT solicitado_por, aprobado_por FROM ventas.reembolsos WHERE id = $1")
            .bind(r.id.valor())
            .fetch_one(&mut *bd::transaccion_de(&b.app, e.empresa).await.unwrap())
            .await
            .unwrap();
    assert_eq!(quien, (e.personas[0].valor(), e.personas[1].valor()));
    assert_eq!(
        (
            auditadas(&b, &e, "crear", "reembolso").await,
            auditadas(&b, &e, "aprobar", "reembolso").await
        ),
        (1, 1)
    );
}

#[tokio::test]
async fn rechazar_una_devolucion_libera_su_monto_y_la_base_exige_sus_reglas() {
    // Aceptación: 020-V14
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, None));
    let (_, pago) = pago_aprobado(&s, &e).await;
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar, Permiso::ReembolsosAprobar]);
    let decide = actor(&e, 1, &[Permiso::ReembolsosAprobar]);
    let sin_permiso = actor(&e, 2, &[Permiso::ReembolsosRegistrar]);
    let datos = |centimos: i64| DatosReembolso {
        monto_centimos: centimos,
        motivo: "Pagó dos veces".into(),
    };
    let r1 = s
        .registrar_reembolso(&pide, e.empresa, pago, datos(28_000))
        .await
        .unwrap();
    assert_eq!(
        s.registrar_reembolso(&pide, e.empresa, pago, datos(1))
            .await
            .unwrap_err(),
        ErrorServicioVentas::Dominio(ErrorVentas::ReembolsoExcedido),
        "pendiente, reserva todo el pago"
    );
    assert_eq!(
        s.rechazar_reembolso(&sin_permiso, e.empresa, r1.id, "No".into())
            .await
            .unwrap_err(),
        ErrorServicioVentas::SinPermiso
    );
    assert_eq!(
        s.rechazar_reembolso(&pide, e.empresa, r1.id, "No".into())
            .await
            .unwrap_err(),
        ErrorServicioVentas::Dominio(ErrorVentas::AprobadorEsSolicitante),
        "quien la registró no la rechaza"
    );
    let rechazado = s
        .rechazar_reembolso(&decide, e.empresa, r1.id, "No pagó dos veces".into())
        .await
        .unwrap();
    assert!(rechazado.rechazado && !rechazado.aprobado);
    assert_eq!(
        s.aprobar_reembolso(&decide, e.empresa, r1.id).await.unwrap_err(),
        ErrorServicioVentas::Dominio(ErrorVentas::ReembolsoYaRechazado)
    );
    assert_eq!(auditadas(&b, &e, "rechazar", "reembolso").await, 1);
    // El monto quedó libre: se pueden pedir otras devoluciones por todo el pago.
    let r2 = s
        .registrar_reembolso(&pide, e.empresa, pago, datos(14_000))
        .await
        .unwrap();
    s.aprobar_reembolso(&decide, e.empresa, r2.id).await.unwrap();
    let r3 = s
        .registrar_reembolso(&pide, e.empresa, pago, datos(14_000))
        .await
        .unwrap();
    // Las reglas también están en la base.
    let rechazo = |id: ReembolsoId, por: Uuid, completo: bool| {
        format!(
            "UPDATE ventas.reembolsos SET rechazado_por = '{por}'{} WHERE id = '{}'",
            if completo {
                ", rechazado_en = now(), motivo_rechazo = 'x'"
            } else {
                ""
            },
            id.valor()
        )
    };
    let (pidio, otra) = (e.personas[0].valor(), e.personas[1].valor());
    assert!(
        rechaza(
            &b,
            &e,
            &rechazo(r3.id, otra, false),
            "reembolsos_rechazo_completo"
        )
        .await,
        "rechazado_por sin rechazado_en ni motivo"
    );
    assert!(
        rechaza(
            &b,
            &e,
            &rechazo(r3.id, pidio, true),
            "reembolsos_rechazador_distinto"
        )
        .await,
        "rechazado por quien lo pidió"
    );
    assert!(
        rechaza(
            &b,
            &e,
            &rechazo(r2.id, otra, true),
            "reembolsos_aprobado_o_rechazado"
        )
        .await,
        "aprobado y rechazado a la vez"
    );
}

/// Las devoluciones por aprobar que ve quien ve esas marcas (`None` = todas), con el límite por defecto.
async fn por_aprobar(b: &Bases, empresa: EmpresaId, marcas: Option<&[MarcaId]>) -> Vec<ReembolsoPorAprobar> {
    consultas(b)
        .reembolsos_por_aprobar(empresa, marcas, Limite::desde(None))
        .await
        .unwrap()
}

/// Los ids de esas devoluciones, en su orden.
fn ids(lista: &[ReembolsoPorAprobar]) -> Vec<ReembolsoId> {
    lista.iter().map(|r| r.id).collect()
}

/// Otra marca de la empresa, con un producto suyo de S/ 280 a la venta.
async fn producto_de_otra_marca(b: &Bases, e: &Entorno, s: &impl ComandosVentas) -> (MarcaId, ProductoId) {
    let mut tx = bd::transaccion_de(&b.dueno, e.empresa).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ($1, 'Consultora', 'CON', '#123456') RETURNING id",
    )
    .bind(e.empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (marca, todo) = (MarcaId::desde(id), actor(e, 2, &TODOS));
    let datos = DatosProducto {
        marca_id: marca,
        responsable_id: None,
        nombre: "Curso de ventas".into(),
        tipo: "curso".into(),
        precio_centimos: 28_000,
        moneda: "PEN".into(),
    };
    let p = s.crear_producto(&todo, e.empresa, datos).await.unwrap();
    s.cambiar_estado_producto(&todo, e.empresa, p.id, "a_la_venta")
        .await
        .unwrap();
    (marca, p.id)
}

#[tokio::test]
async fn las_devoluciones_por_aprobar_son_las_pendientes_primero_la_que_mas_espera() {
    // Aceptación: 020-V16
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, None));
    let (_, pago) = pago_aprobado(&s, &e).await;
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar]);
    let decide = actor(&e, 1, &[Permiso::ReembolsosAprobar]);
    let mut pedidas = vec![];
    for (centimos, motivo) in [
        (10_000, "Una"),
        (5_000, "Dos"),
        (3_050, "Tres"),
        (2_000, "Cuatro"),
    ] {
        let datos = DatosReembolso {
            monto_centimos: centimos,
            motivo: motivo.into(),
        };
        let r = s
            .registrar_reembolso(&pide, e.empresa, pago, datos)
            .await
            .unwrap();
        pedidas.push(r.id);
    }
    // Los ids (UUID v7) ya salen en orden: para que la prueba note si manda la hora, la última pasa a ser la más vieja.
    let mut tx = bd::transaccion_de(&b.dueno, e.empresa).await.unwrap();
    sqlx::query("UPDATE ventas.reembolsos SET creado_en = creado_en - interval '1 day' WHERE id = $1")
        .bind(pedidas[3].valor())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    pedidas.rotate_right(1);
    let antes = por_aprobar(&b, e.empresa, None).await;
    assert_eq!(ids(&antes), pedidas, "manda la hora en que se pidió, no el id");
    s.aprobar_reembolso(&decide, e.empresa, pedidas[1]).await.unwrap();
    s.rechazar_reembolso(&decide, e.empresa, pedidas[2], "No corresponde".into())
        .await
        .unwrap();
    let lista = por_aprobar(&b, e.empresa, None).await;
    assert_eq!(
        ids(&lista),
        [pedidas[0], pedidas[3]],
        "la aprobada y la rechazada ya no esperan"
    );
    let r = &lista[1];
    assert_eq!(
        (r.pago, r.contacto, r.solicitado_por),
        (pago, e.contacto, e.personas[0])
    );
    assert_eq!(
        (
            r.monto_centimos,
            r.moneda.as_str(),
            r.motivo.as_str(),
            r.nombre_producto.as_str()
        ),
        (3_050, "PEN", "Tres", "Retiro de diciembre")
    );
    let una = consultas(&b)
        .reembolsos_por_aprobar(e.empresa, None, Limite::desde(Some(1)))
        .await
        .unwrap();
    assert_eq!(ids(&una), pedidas[..1], "el límite deja la que más espera");
}

#[tokio::test]
async fn las_devoluciones_por_aprobar_no_muestran_otra_empresa_ni_una_marca_que_no_se_ve() {
    // Aceptación: 020-V16
    // Seguridad: empresa ajena y pedidos con algún producto de una marca que no se ve
    let Some(b) = bases().await else { return };
    let (e, otra, s) = (entorno(&b).await, entorno(&b).await, servicio(&b, None));
    let todo = actor(&e, 2, &TODOS);
    let datos = || DatosReembolso {
        monto_centimos: 1_000,
        motivo: "Pagó dos veces".into(),
    };
    let (_, pago) = pago_aprobado(&s, &e).await;
    let sola = s
        .registrar_reembolso(&todo, e.empresa, pago, datos())
        .await
        .unwrap()
        .id;
    // Un pedido con un producto de cada marca: solo lo ve quien ve las dos.
    let (consultora, curso) = producto_de_otra_marca(&b, &e, &s).await;
    let retiro = producto(&s, &e).await;
    let item = |producto| ItemNuevo {
        producto,
        cantidad: 1,
        precio_unitario_centimos: None,
        descuento_centimos: 0,
    };
    let mixto = DatosPedido {
        contacto_id: e.contacto,
        oportunidad_id: None,
        moneda: "PEN".into(),
        items: vec![item(retiro), item(curso)],
    };
    let mixto = s.crear_pedido(&todo, e.empresa, mixto).await.unwrap().id;
    let pago = s
        .registrar_pago(&todo, e.empresa, mixto, captura(56_000, None, None))
        .await
        .unwrap()
        .id;
    s.revisar_pago(&todo, e.empresa, pago, Revision::Aprobar)
        .await
        .unwrap();
    let mixta = s
        .registrar_reembolso(&todo, e.empresa, pago, datos())
        .await
        .unwrap()
        .id;
    let todas = por_aprobar(&b, e.empresa, None).await;
    assert_eq!(ids(&todas), [sola, mixta], "una fila por devolución");
    assert_eq!(todas[1].nombre_producto, "Retiro de diciembre, Curso de ventas");
    assert_eq!(ids(&por_aprobar(&b, e.empresa, Some(&[e.marca])).await), [sola]);
    assert!(
        por_aprobar(&b, e.empresa, Some(&[consultora])).await.is_empty(),
        "el pedido mixto trae otra marca"
    );
    assert_eq!(
        ids(&por_aprobar(&b, e.empresa, Some(&[e.marca, consultora])).await),
        [sola, mixta]
    );
    assert!(
        por_aprobar(&b, e.empresa, Some(&[])).await.is_empty(),
        "sin marcas, ninguna"
    );
    assert!(
        por_aprobar(&b, otra.empresa, None).await.is_empty(),
        "lo de otra empresa no se ve"
    );
}

#[tokio::test]
async fn dos_reembolsos_a_la_vez_no_pasan_del_pago() {
    // Aceptación: 020-V10
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, None));
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar]);
    for _ in 0..4 {
        let (_, pago) = pago_aprobado(&s, &e).await;
        let datos = DatosReembolso {
            monto_centimos: 20_000,
            motivo: "Devolución".into(),
        };
        let (r1, r2) = tokio::join!(
            s.registrar_reembolso(&pide, e.empresa, pago, datos.clone()),
            s.registrar_reembolso(&pide, e.empresa, pago, datos.clone()),
        );
        let exceso = ErrorServicioVentas::Dominio(ErrorVentas::ReembolsoExcedido);
        assert_eq!(
            [r1.is_ok(), r2.is_ok()].iter().filter(|x| **x).count(),
            1,
            "solo uno cabe en S/ 280"
        );
        assert!(
            [r1.map(|_| ()), r2.map(|_| ())]
                .iter()
                .any(|r| r.as_ref().err() == Some(&exceso))
        );
        let suma = contar(
            &b,
            e.empresa,
            &format!(
                "SELECT COALESCE(sum(monto), 0)::bigint FROM ventas.reembolsos WHERE pago_id = '{}'",
                pago.valor()
            ),
        )
        .await;
        assert_eq!(suma, 200, "200,00 devueltos: nunca más que el pago de 280,00");
    }
}

#[tokio::test]
async fn el_cobro_de_varios_items_sale_de_una_consulta_con_lo_pagado_y_lo_devuelto() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, Some(50)));
    let producto = producto(&s, &e).await;
    let (sin_pagos, con_pago) = (pedido(&s, &e, producto).await, pedido(&s, &e, producto).await);
    let atencion = actor(&e, 2, &TODOS);
    let pago = s
        .registrar_pago(&atencion, e.empresa, con_pago.id, captura(28_000, None, None))
        .await
        .unwrap();
    s.revisar_pago(&atencion, e.empresa, pago.id, Revision::Aprobar)
        .await
        .unwrap();
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar]);
    let aprueba = actor(&e, 1, &[Permiso::ReembolsosAprobar]);
    let datos = DatosReembolso {
        monto_centimos: 8_000,
        motivo: "Descuento".into(),
    };
    let r = s
        .registrar_reembolso(&pide, e.empresa, pago.id, datos)
        .await
        .unwrap();
    let preguntas = [sin_pagos.items[0], con_pago.items[0]].map(|item| PreguntaDeCobro {
        item,
        porcentaje_separacion: 50,
        limite_pago: None,
    });
    let c = consultas(&b);
    let antes = c
        .cobros_de_items(e.empresa, &preguntas, time::OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert_eq!(
        antes
            .iter()
            .find(|x| x.item == con_pago.items[0])
            .unwrap()
            .pagado_centimos,
        28_000,
        "sin aprobar no baja lo pagado"
    );
    s.aprobar_reembolso(&aprueba, e.empresa, r.id).await.unwrap();
    let despues = c
        .cobros_de_items(e.empresa, &preguntas, time::OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert_eq!(despues.len(), 2);
    let pagado = |item| despues.iter().find(|x| x.item == item).unwrap();
    assert_eq!(
        (
            pagado(sin_pagos.items[0]).pagado_centimos,
            pagado(sin_pagos.items[0]).saldo_centimos
        ),
        (0, 28_000)
    );
    assert_eq!(
        (
            pagado(con_pago.items[0]).pagado_centimos,
            pagado(con_pago.items[0]).saldo_centimos
        ),
        (20_000, 8_000)
    );
    assert!(c.existe_producto(e.empresa, producto).await.unwrap());
    let otra = entorno(&b).await;
    assert!(
        !c.existe_producto(otra.empresa, producto).await.unwrap(),
        "de otra empresa no existe"
    );
    let vacio = c
        .cobros_de_items(otra.empresa, &preguntas, time::OffsetDateTime::now_utc())
        .await
        .unwrap();
    assert!(vacio.is_empty(), "los ítems de otra empresa no aparecen");
}

#[tokio::test]
async fn las_referencias_de_otra_empresa_o_de_otro_contacto_se_rechazan() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, otra, s) = (entorno(&b).await, entorno(&b).await, servicio(&b, None));
    let producto = producto(&s, &e).await;
    let atencion = actor(&e, 2, &TODOS);
    let base = |contacto, oportunidad| DatosPedido {
        contacto_id: contacto,
        oportunidad_id: oportunidad,
        moneda: "PEN".into(),
        items: vec![ItemNuevo {
            producto,
            cantidad: 1,
            precio_unitario_centimos: None,
            descuento_centimos: 0,
        }],
    };
    let otro_contacto = otro_contacto(&b, &e).await;
    let oportunidad = Some(kernel::OportunidadId::desde(e.oportunidad));
    let r = s
        .crear_pedido(&atencion, e.empresa, base(otro_contacto, oportunidad))
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::ReferenciaInvalida("la oportunidad"),
        "una oportunidad de OTRO contacto"
    );
    let r = s
        .crear_pedido(&atencion, e.empresa, base(otra.contacto, None))
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::ReferenciaInvalida("el contacto"),
        "un contacto de otra empresa"
    );
    let nuevo = DatosProducto {
        marca_id: otra.marca,
        responsable_id: None,
        nombre: "X".into(),
        tipo: "curso".into(),
        precio_centimos: 100,
        moneda: "PEN".into(),
    };
    let r = s.crear_producto(&atencion, e.empresa, nuevo).await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::ReferenciaInvalida("la marca")
    );
    let pedido = pedido(&s, &e, producto).await;
    let r = s
        .registrar_pago(
            &atencion,
            e.empresa,
            pedido.id,
            captura(100, None, Some(otra.archivo)),
        )
        .await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::ReferenciaInvalida("el comprobante"),
        "una captura de otra empresa"
    );
}

/// Corre `sql` como `crm_app` con la empresa fijada y dice si la base lo rechazó con ese texto en su mensaje.
async fn rechaza(b: &Bases, e: &Entorno, sql: &str, texto: &str) -> bool {
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    match sqlx::query(AssertSqlSafe(sql.to_owned())).execute(&mut *tx).await {
        Err(sqlx::Error::Database(d)) => {
            d.message().contains(texto) || d.constraint().is_some_and(|c| c.contains(texto))
        }
        _ => false,
    }
}

#[tokio::test]
async fn la_base_rechaza_los_datos_que_rompen_las_restricciones_del_plan() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, None));
    let (pedido_id, pago) = pago_aprobado(&s, &e).await;
    let producto = contar_texto(&b, &e, "SELECT id::text FROM ventas.productos LIMIT 1").await;
    let pedido2 = pedido(&s, &e, ProductoId::desde(producto.parse().unwrap())).await;
    let item = |cantidad: i32, descuento: &str| {
        format!(
            "INSERT INTO ventas.pedido_items (empresa_id, pedido_id, producto_id, cantidad, precio_unitario, descuento) VALUES ('{}', '{}', '{producto}', {cantidad}, 10.00, {descuento})",
            e.empresa.valor(),
            pedido2.id.valor()
        )
    };
    assert!(
        rechaza(&b, &e, &item(0, "0"), "pedido_items_cantidad").await,
        "cantidad 0"
    );
    assert!(
        rechaza(&b, &e, &item(1, "10.01"), "pedido_items_descuento_razonable").await,
        "descuento mayor que el ítem"
    );
    assert!(
        rechaza(&b, &e, &item(1, "10"), "pedido_items_un_producto_por_pedido").await,
        "el mismo producto otra vez"
    );
    let moneda = format!(
        "INSERT INTO ventas.pedidos (empresa_id, contacto_id, estado, moneda) VALUES ('{}', '{}', 'abierto', 'EUR')",
        e.empresa.valor(),
        e.contacto.valor()
    );
    assert!(
        rechaza(&b, &e, &moneda, "pedidos_moneda").await,
        "moneda que no es PEN ni USD"
    );
    let reembolso = |monto: &str, aprobado: &str| {
        format!(
            "INSERT INTO ventas.reembolsos (empresa_id, pago_id, monto, motivo, solicitado_por, aprobado_por, aprobado_en) VALUES ('{}', '{}', {monto}, 'x', '{}', {aprobado}, {})",
            e.empresa.valor(),
            pago.valor(),
            e.personas[0].valor(),
            if aprobado == "NULL" { "NULL" } else { "now()" }
        )
    };
    assert!(
        rechaza(&b, &e, &reembolso("0", "NULL"), "reembolsos_monto_positivo").await,
        "monto 0"
    );
    let mismo = format!("'{}'", e.personas[0].valor());
    assert!(
        rechaza(&b, &e, &reembolso("1", &mismo), "reembolsos_aprobador_distinto").await,
        "aprobado por quien lo pidió"
    );
    // Un pago no puede citar el enlace de otro pedido.
    let enlace = DatosEnlace {
        monto: MontoDelEnlace::Total,
        url: "https://pago.example/x".into(),
        enviado: false,
        vence_en: None,
    };
    let atencion = actor(&e, 2, &TODOS);
    let enlace = s
        .registrar_enlace(&atencion, e.empresa, pedido2.id, enlace)
        .await
        .unwrap();
    let ajeno = DatosPago {
        enlace_pago_id: Some(enlace.id),
        ..captura(100, None, None)
    };
    let r = s.registrar_pago(&atencion, e.empresa, pedido_id, ajeno).await;
    assert_eq!(
        r.unwrap_err(),
        ErrorServicioVentas::ReferenciaInvalida("el enlace de pago")
    );
}

#[tokio::test]
async fn el_cobro_trae_la_excepcion_los_pagos_y_los_enlaces_en_un_solo_viaje() {
    // Aceptación: 020-V5
    let Some(b) = bases().await else { return };
    let (e, s) = (entorno(&b).await, servicio(&b, Some(50)));
    let producto = producto(&s, &e).await;
    let pedido = pedido(&s, &e, producto).await;
    let todo = actor(&e, 2, &TODOS);
    let mut pagos = vec![];
    for operacion in ["A", "B"] {
        let p = s
            .registrar_pago(
                &todo,
                e.empresa,
                pedido.id,
                captura(28_000, Some(operacion), Some(e.archivo)),
            )
            .await
            .unwrap();
        s.revisar_pago(&todo, e.empresa, p.id, Revision::Aprobar)
            .await
            .unwrap();
        pagos.push(p.id);
    }
    let pendiente = s
        .registrar_pago(&todo, e.empresa, pedido.id, captura(5_000, None, None))
        .await
        .unwrap();
    let enlace = DatosEnlace {
        monto: MontoDelEnlace::Total,
        url: "https://pago.example/x".into(),
        enviado: false,
        vence_en: None,
    };
    s.registrar_enlace(&todo, e.empresa, pedido.id, enlace)
        .await
        .unwrap();
    let c = consultas(&b);
    let pregunta = PreguntaDeCobro {
        item: pedido.items[0],
        porcentaje_separacion: 50,
        limite_pago: None,
    };
    let ahora = time::OffsetDateTime::now_utc();
    let cobro = c
        .cobros_de_items(e.empresa, &[pregunta], ahora)
        .await
        .unwrap()
        .remove(0);
    assert_eq!(
        cobro.excepcion,
        Some(ventas_api::ExcepcionLeida::Duplicado {
            pago: pagos[1],
            monto_centimos: 28_000
        })
    );
    assert_eq!(
        (
            cobro.pagos.len(),
            cobro.enlaces,
            cobro.enlace_enviado,
            cobro.moneda.as_str()
        ),
        (3, 1, false, "PEN")
    );
    let por_revisar = cobro.pagos.iter().find(|p| p.id == pendiente.id).unwrap();
    assert_eq!(
        (
            por_revisar.estado.as_str(),
            por_revisar.via.as_str(),
            por_revisar.comprobante
        ),
        ("por_revisar", "yape", None)
    );
    assert!(
        cobro.pagos.iter().any(|p| p.comprobante == Some(e.archivo)),
        "la captura viaja con el pago"
    );
    // Registrar la devolución del repetido apaga la alerta.
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar]);
    let datos = DatosReembolso {
        monto_centimos: 28_000,
        motivo: "Pagó dos veces".into(),
    };
    s.registrar_reembolso(&pide, e.empresa, pagos[1], datos)
        .await
        .unwrap();
    let despues = c
        .cobros_de_items(e.empresa, &[pregunta], ahora)
        .await
        .unwrap()
        .remove(0);
    assert_eq!(despues.excepcion, None);
    assert_eq!(
        despues.pagos.iter().map(|p| p.reembolsado_centimos).sum::<i64>(),
        28_000
    );
}

#[tokio::test]
async fn los_productos_se_leen_por_id_y_por_marca_y_las_compras_posteriores_en_un_viaje() {
    // Aceptación: 020-V8
    let Some(b) = bases().await else { return };
    let (e, otra, s) = (entorno(&b).await, entorno(&b).await, servicio(&b, None));
    let a = producto(&s, &e).await;
    let pedido_a = pedido(&s, &e, a).await;
    let c = consultas(&b);
    let por_id = c.productos_de_ids(e.empresa, &[a]).await.unwrap();
    assert_eq!(
        (
            por_id[0].nombre.as_str(),
            por_id[0].estado.as_str(),
            por_id[0].precio_centimos
        ),
        ("Retiro de diciembre", "a_la_venta", 28_000)
    );
    assert!(
        c.productos_de_ids(otra.empresa, &[a]).await.unwrap().is_empty(),
        "de otra empresa no viene"
    );
    assert_eq!(
        c.productos_por_marcas(e.empresa, "evento", None)
            .await
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        c.productos_por_marcas(e.empresa, "evento", Some(&[e.marca]))
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(
        c.productos_por_marcas(e.empresa, "evento", Some(&[otra.marca]))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        c.productos_por_marcas(e.empresa, "curso", None)
            .await
            .unwrap()
            .is_empty()
    );
    // «Compró después»: otro producto, con un pago aprobado, y después de la hora de la pregunta.
    let evento = producto(&s, &e).await;
    let todo = actor(&e, 2, &TODOS);
    let pago = s
        .registrar_pago(&todo, e.empresa, pedido_a.id, captura(28_000, None, None))
        .await
        .unwrap();
    let antes = time::OffsetDateTime::now_utc() - time::Duration::hours(1);
    let pregunta = |evento, despues_de| ventas_api::CompraPosterior {
        evento,
        contacto: e.contacto,
        despues_de,
    };
    let sin_aprobar = c
        .compraron_despues(e.empresa, &[pregunta(evento, antes)])
        .await
        .unwrap();
    assert!(sin_aprobar.is_empty(), "un pago por revisar no es una compra");
    s.revisar_pago(&todo, e.empresa, pago.id, Revision::Aprobar)
        .await
        .unwrap();
    let preguntas = [
        pregunta(evento, antes),
        pregunta(a, antes),
        pregunta(evento, time::OffsetDateTime::now_utc() + time::Duration::hours(1)),
    ];
    let cumplen = c.compraron_despues(e.empresa, &preguntas).await.unwrap();
    let claves: Vec<_> = cumplen.iter().map(|p| (p.evento, p.contacto)).collect();
    assert_eq!(
        claves,
        vec![(evento, e.contacto)],
        "solo la del producto distinto y anterior a la compra"
    );
}

#[tokio::test]
async fn las_marcas_y_la_captura_de_un_pago_se_leen_para_ocultar_lo_que_no_se_ve() {
    // Seguridad: marca y comprobante de un pago
    let Some(b) = bases().await else { return };
    let (e, otra, s) = (entorno(&b).await, entorno(&b).await, servicio(&b, None));
    let pedido = pedido(&s, &e, producto(&s, &e).await).await;
    let todo = actor(&e, 2, &TODOS);
    let pago = s
        .registrar_pago(
            &todo,
            e.empresa,
            pedido.id,
            captura(14_000, None, Some(e.archivo)),
        )
        .await
        .unwrap();
    s.revisar_pago(&todo, e.empresa, pago.id, Revision::Aprobar)
        .await
        .unwrap();
    let pide = actor(&e, 0, &[Permiso::ReembolsosRegistrar]);
    let datos = DatosReembolso {
        monto_centimos: 100,
        motivo: "x".into(),
    };
    let reembolso = s
        .registrar_reembolso(&pide, e.empresa, pago.id, datos)
        .await
        .unwrap();
    let escritura = EscrituraVentasPg::nuevo(b.app.clone());
    for objetivo in [
        Objetivo::Pedido(pedido.id),
        Objetivo::Pago(pago.id),
        Objetivo::Reembolso(reembolso.id),
    ] {
        let marcas = escritura.marcas_de(e.empresa, objetivo).await.unwrap();
        assert_eq!(marcas, Some(vec![e.marca]), "{objetivo:?}");
        assert_eq!(
            escritura.marcas_de(otra.empresa, objetivo).await.unwrap(),
            None,
            "de otra empresa no existe: {objetivo:?}"
        );
    }
    let lectura = LecturaVentasPg::nuevo(b.app.clone());
    let c = lectura.del_pago(e.empresa, pago.id).await.unwrap().unwrap();
    assert_eq!((c.comprobante, c.marcas), (Some(e.archivo), vec![e.marca]));
    assert!(lectura.del_pago(otra.empresa, pago.id).await.unwrap().is_none());
}
