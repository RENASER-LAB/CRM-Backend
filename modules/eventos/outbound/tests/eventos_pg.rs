//! Eventos en PostgreSQL 18: crear todo o nada, inscribir bajo concurrencia (cupos y códigos), la lista de espera con su oferta de
//! 12 horas, los recordatorios, y que cada relación del diseño sea una clave foránea real. Necesitan `TEST_DATABASE_URL` y
//! `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se saltan, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::*;
use eventos_application::{
    CargarInscripcion, CargarRecordatorio, ErrorGuardar, GuardarEspera, GuardarEvento, GuardarInscripcion,
    GuardarRecordatorio, LeerEspera, LeerEventos, LeerInscritos, NuevoEvento, NuevoProducto, Periodo,
};
use eventos_domain::Inscripcion;
use kernel::Limite;
use std::collections::BTreeSet;
use std::sync::Arc;

#[tokio::test]
async fn crear_un_evento_guarda_producto_evento_fecha_y_tres_recordatorios_con_su_auditoria() {
    // Aceptación: 020-E8
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 2).await;
    let ev = crear_evento(&b, &e, "Taller de liderazgo", 28_000, Some(30)).await;
    assert_eq!(contar(&b, e.empresa, "ventas.productos").await, 1);
    assert_eq!(contar(&b, e.empresa, "eventos.eventos").await, 1);
    assert_eq!(contar(&b, e.empresa, "eventos.fechas_evento").await, 1);
    assert_eq!(contar(&b, e.empresa, "eventos.recordatorios").await, 3);
    assert_eq!(
        contar(&b, e.empresa, "eventos.auditoria").await,
        1,
        "una fila de auditoría en la misma transacción"
    );
    let leido = lectura(&b).evento(e.empresa, ev.producto).await.unwrap().unwrap();
    let mut momentos: Vec<_> = leido.recordatorios.iter().map(|r| r.momento.as_str()).collect();
    momentos.sort_unstable();
    assert_eq!(momentos, ["24h-antes-con-qr", "2h-antes", "confirmacion"]);
    assert!(
        leido
            .recordatorios
            .iter()
            .all(|r| !r.sin_plantilla && r.alcance == 0)
    );
    assert_eq!(leido.fechas.len(), 1);
    assert_eq!(leido.porcentaje_separacion, 50);
}

#[tokio::test]
async fn si_algo_falla_al_crear_no_queda_nada_a_medias() {
    // Aceptación: 020-E8
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 1).await;
    let otra = entorno(&b, 1).await;
    let f = fecha(None);
    // La plantilla es de OTRA empresa: la clave foránea compuesta la rechaza al final, con el producto y la fecha ya insertados.
    let mut recordatorios = recordatorios(&e, f.inicia_en());
    recordatorios[2].plantilla = Some(otra.plantilla);
    let nuevo = NuevoEvento {
        producto: NuevoProducto {
            marca: e.marca,
            responsable: None,
            nombre: "Fallido".into(),
            precio_centavos: 100,
            moneda: eventos_application::Moneda::Pen,
        },
        dirige: None,
        porcentaje_separacion: 50,
        enlace_grupo: None,
        fecha: f,
        recordatorios,
    };
    let r = escritura(&b).crear_evento(e.empresa, &autor(), &nuevo).await;
    assert_eq!(r.unwrap_err(), ErrorGuardar::NoExiste);
    for tabla in [
        "ventas.productos",
        "eventos.eventos",
        "eventos.fechas_evento",
        "eventos.recordatorios",
        "eventos.auditoria",
    ] {
        assert_eq!(contar(&b, e.empresa, tabla).await, 0, "{tabla}");
    }
}

#[tokio::test]
async fn un_recordatorio_sin_plantilla_se_guarda_y_la_lectura_lo_dice() {
    // Aclarado 18: recordatorios.plantilla_id es opcional.
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 1).await;
    let f = fecha(None);
    let mut lista = recordatorios(&e, f.inicia_en());
    lista[1].plantilla = None;
    let nuevo = NuevoEvento {
        producto: NuevoProducto {
            marca: e.marca,
            responsable: None,
            nombre: "Sin plantilla".into(),
            precio_centavos: 0,
            moneda: eventos_application::Moneda::Pen,
        },
        dirige: None,
        porcentaje_separacion: 0,
        enlace_grupo: None,
        fecha: f,
        recordatorios: lista,
    };
    let ev = escritura(&b)
        .crear_evento(e.empresa, &autor(), &nuevo)
        .await
        .unwrap();
    let leido = lectura(&b).evento(e.empresa, ev.producto).await.unwrap().unwrap();
    assert_eq!(leido.recordatorios.iter().filter(|r| r.sin_plantilla).count(), 1);
}

#[tokio::test]
async fn dos_inscripciones_a_la_vez_por_el_ultimo_cupo_solo_dejan_pasar_a_una() {
    // Aceptación: 020-E9
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 8).await;
    let ev = crear_evento(&b, &e, "Taller", 0, Some(3)).await;
    let w = Arc::new(escritura(&b));
    let tareas: Vec<_> = e
        .contactos
        .iter()
        .map(|c| {
            let (w, p) = (w.clone(), pedida(&ev, *c, 0, true));
            let empresa = e.empresa;
            tokio::spawn(async move { w.inscribir(empresa, &autor(), &p).await })
        })
        .collect();
    let mut bien = 0;
    for t in tareas {
        match t.await.unwrap() {
            Ok(_) => bien += 1,
            Err(ErrorGuardar::SinCupo) => {}
            Err(otro) => panic!("error inesperado: {otro:?}"),
        }
    }
    assert_eq!(bien, 3, "8 a la vez por 3 cupos: pasan exactamente 3");
    assert_eq!(contar(&b, e.empresa, "eventos.inscripciones").await, 3);
}

#[tokio::test]
async fn dos_codigos_a_la_vez_nunca_se_repiten_ni_entre_fechas_distintas() {
    // Aceptación: 020-E9
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 6).await;
    let uno = crear_evento(&b, &e, "Taller uno", 0, None).await;
    let otro = crear_evento(&b, &e, "Taller dos", 0, None).await;
    let w = Arc::new(escritura(&b));
    let tareas: Vec<_> = e
        .contactos
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let (w, p) = (
                w.clone(),
                pedida(if i % 2 == 0 { &uno } else { &otro }, *c, 0, true),
            );
            let empresa = e.empresa;
            tokio::spawn(async move {
                w.inscribir(empresa, &autor(), &p)
                    .await
                    .unwrap()
                    .inscripcion
                    .codigo()
                    .to_string()
            })
        })
        .collect();
    let mut codigos = BTreeSet::new();
    for t in tareas {
        codigos.insert(t.await.unwrap());
    }
    let esperados: BTreeSet<String> = (1..=6).map(|n| format!("TAL-{n:04}")).collect();
    assert_eq!(codigos, esperados, "seis códigos seguidos, ninguno repetido");
}

#[tokio::test]
async fn cada_empresa_empieza_su_numeracion_en_0001() {
    // Aclarado 20: el código es único dentro de la empresa (UNIQUE (empresa_id, codigo)).
    let Some(b) = bases().await else { return };
    let (a, c) = (entorno(&b, 1).await, entorno(&b, 1).await);
    let (ea, ec) = (
        crear_evento(&b, &a, "Taller", 0, None).await,
        crear_evento(&b, &c, "Taller", 0, None).await,
    );
    let w = escritura(&b);
    let ha = w
        .inscribir(a.empresa, &autor(), &pedida(&ea, a.contactos[0], 0, true))
        .await
        .unwrap();
    let hc = w
        .inscribir(c.empresa, &autor(), &pedida(&ec, c.contactos[0], 0, true))
        .await
        .unwrap();
    assert_eq!(ha.inscripcion.codigo().to_string(), "TAL-0001");
    assert_eq!(hc.inscripcion.codigo().to_string(), "TAL-0001");
}

#[tokio::test]
async fn la_inscripcion_de_pago_crea_el_pedido_en_la_misma_transaccion_con_una_cantidad_por_persona() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 2).await;
    let ev = crear_evento(&b, &e, "Taller", 28_000, None).await;
    let w = escritura(&b);
    let h = w
        .inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[0], 2, false))
        .await
        .unwrap();
    let item = h.pedido_item.expect("de pago: hay pedido");
    let mut tx = plataforma::bd::transaccion_de(&b.dueno, e.empresa).await.unwrap();
    let cantidad: i32 =
        sqlx::query_scalar("SELECT cantidad FROM ventas.pedido_items WHERE empresa_id = $1 AND id = $2")
            .bind(e.empresa.valor())
            .bind(item.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    drop(tx);
    assert_eq!(cantidad, 3, "cada persona paga: 1 + 2 acompañantes (aclarado 17)");
    // El mismo contacto otra vez: la inscripción falla, y el pedido que ya se había creado se deshace con ella.
    let r = w
        .inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[0], 0, false))
        .await;
    assert_eq!(r.unwrap_err(), ErrorGuardar::YaInscrito);
    assert_eq!(
        contar(&b, e.empresa, "ventas.pedidos").await,
        1,
        "no queda un pedido huérfano"
    );
}

#[tokio::test]
async fn el_lead_tiene_que_ser_del_mismo_contacto() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 2).await;
    let ev = crear_evento(&b, &e, "Taller", 0, None).await;
    let w = escritura(&b);
    let mut ajeno = pedida(&ev, e.contactos[1], 0, true);
    ajeno.lead = Some(eventos_api::LeadId::desde(e.leads[0])); // el lead del contacto 0, inscribiendo al contacto 1
    assert_eq!(
        w.inscribir(e.empresa, &autor(), &ajeno).await.unwrap_err(),
        ErrorGuardar::NoExiste
    );
    let mut propio = pedida(&ev, e.contactos[1], 0, true);
    propio.lead = Some(eventos_api::LeadId::desde(e.leads[1]));
    assert!(w.inscribir(e.empresa, &autor(), &propio).await.is_ok());
}

#[tokio::test]
async fn un_cambio_sobre_una_inscripcion_que_ya_cambio_es_conflicto() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 1).await;
    let ev = crear_evento(&b, &e, "Taller", 100, None).await;
    let w = escritura(&b);
    let h = w
        .inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[0], 0, false))
        .await
        .unwrap();
    let antes: Inscripcion = CargarInscripcion::por_id(&w, e.empresa, h.id)
        .await
        .unwrap()
        .unwrap()
        .inscripcion;
    let mut confirmada = antes.clone();
    confirmada.confirmar().unwrap();
    GuardarInscripcion::guardar_cambio(&w, e.empresa, &autor(), h.id, &antes, &confirmada)
        .await
        .unwrap();
    let mut cancelada = antes.clone();
    cancelada.cancelar().unwrap();
    // Con `antes` viejo (registrada): la fila ya está confirmada, así que no se pisa.
    let r = GuardarInscripcion::guardar_cambio(&w, e.empresa, &autor(), h.id, &antes, &cancelada).await;
    assert_eq!(r.unwrap_err(), ErrorGuardar::Conflicto);
    assert_eq!(
        CargarInscripcion::por_id(&w, e.empresa, h.id)
            .await
            .unwrap()
            .unwrap()
            .inscripcion
            .estado()
            .como_texto(),
        "confirmada"
    );
}

#[tokio::test]
async fn dos_ofertas_a_la_vez_no_ofrecen_el_mismo_cupo() {
    // Aceptación: 020-E9
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 4).await;
    let ev = con_un_cupo_libre(&b, &e).await;
    let w = Arc::new(escritura(&b));
    let tareas: Vec<_> = (0..4)
        .map(|_| {
            let w = w.clone();
            let (empresa, fecha) = (e.empresa, ev.fecha);
            tokio::spawn(async move {
                w.ofrecer_siguiente(empresa, &autor(), fecha, hora(10))
                    .await
                    .unwrap()
            })
        })
        .collect();
    let mut ofrecidas = Vec::new();
    for t in tareas {
        if let Some(o) = t.await.unwrap() {
            ofrecidas.push(o.contacto);
        }
    }
    assert_eq!(ofrecidas, vec![e.contactos[1]], "una sola oferta: al más antiguo");
}

#[tokio::test]
async fn la_oferta_vencida_vuelve_al_final_y_la_cumplida_se_deduce_de_la_inscripcion() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 4).await;
    let ev = con_un_cupo_libre(&b, &e).await;
    let w = escritura(&b);
    let primera = w
        .ofrecer_siguiente(e.empresa, &autor(), ev.fecha, hora(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(primera.contacto, e.contactos[1]);
    assert_eq!(primera.oferta.hasta(), hora(22), "la oferta dura 12 horas");
    // A las 12 horas justas venció: el cupo va a quien nunca tuvo oferta (contacto 2).
    let segunda = w
        .ofrecer_siguiente(e.empresa, &autor(), ev.fecha, hora(22))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(segunda.contacto, e.contactos[2]);
    // Vencieron las dos: primero el que nunca tuvo oferta (3), después los de oferta vencida por orden de vencimiento (1, 2).
    let tercera = w
        .ofrecer_siguiente(e.empresa, &autor(), ev.fecha, hora(40))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(tercera.contacto, e.contactos[3]);
    // La persona 3 acepta: se inscribe con su propio cupo y su oferta queda cumplida (la fila no se borra).
    let mut propia = pedida(&ev, e.contactos[3], 0, true);
    propia.ahora = hora(41);
    escritura(&b)
        .inscribir(e.empresa, &autor(), &propia)
        .await
        .unwrap();
    assert_eq!(
        contar(&b, e.empresa, "eventos.lista_espera").await,
        3,
        "no se borra nada"
    );
    let cola = LeerEspera::de_evento(&lectura(&b), e.empresa, ev.producto, Limite::desde(None))
        .await
        .unwrap();
    assert_eq!(cola.len(), 2, "la cumplida ya no está en la lista");
    // Sin cupo libre (lo ocupa la inscripción de 3), no se ofrece nada.
    assert!(
        w.ofrecer_siguiente(e.empresa, &autor(), ev.fecha, hora(42))
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn el_envio_de_un_recordatorio_se_registra_una_sola_vez_por_inscripcion() {
    // Aceptación: 020-E10
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 2).await;
    let ev = crear_evento(&b, &e, "Taller", 0, None).await;
    let w = escritura(&b);
    let a = w
        .inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[0], 0, true))
        .await
        .unwrap();
    let c = w
        .inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[1], 0, true))
        .await
        .unwrap();
    let recordatorio = w.de_fecha(e.empresa, ev.fecha).await.unwrap()[0].id;
    assert!(
        w.registrar_envio(e.empresa, &autor(), recordatorio, a.id, None)
            .await
            .unwrap()
    );
    assert!(
        !w.registrar_envio(e.empresa, &autor(), recordatorio, a.id, None)
            .await
            .unwrap(),
        "la misma inscripción no repite"
    );
    assert!(
        w.registrar_envio(e.empresa, &autor(), recordatorio, c.id, None)
            .await
            .unwrap(),
        "otra inscripción sí"
    );
    // Dos a la vez para la misma inscripción: solo uno lo anota.
    let w = Arc::new(w);
    let dos: Vec<_> = (0..4)
        .map(|_| {
            let (w, empresa) = (w.clone(), e.empresa);
            tokio::spawn(async move {
                w.registrar_envio(empresa, &autor(), recordatorio, a.id, None)
                    .await
                    .unwrap()
            })
        })
        .collect();
    for t in dos {
        assert!(!t.await.unwrap());
    }
    assert_eq!(contar(&b, e.empresa, "eventos.recordatorio_envios").await, 2);
    let leido = lectura(&b).evento(e.empresa, ev.producto).await.unwrap().unwrap();
    assert_eq!(
        leido
            .recordatorios
            .iter()
            .find(|r| r.id == recordatorio)
            .unwrap()
            .alcance,
        2,
        "el alcance se cuenta"
    );
}

#[tokio::test]
async fn la_lectura_cuenta_el_embudo_el_contador_y_la_puerta() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 3).await;
    let ev = crear_evento(&b, &e, "Taller", 0, None).await;
    let w = escritura(&b);
    let a = w
        .inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[0], 1, true))
        .await
        .unwrap();
    w.inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[1], 0, true))
        .await
        .unwrap();
    let antes = CargarInscripcion::por_id(&w, e.empresa, a.id)
        .await
        .unwrap()
        .unwrap()
        .inscripcion;
    let mut llego = antes.clone();
    llego
        .registrar_llegada(hora(241), eventos_domain::Deuda::Saldada)
        .unwrap();
    GuardarInscripcion::guardar_cambio(&w, e.empresa, &autor(), a.id, &antes, &llego)
        .await
        .unwrap();
    let l = lectura(&b);
    let leido = l.evento(e.empresa, ev.producto).await.unwrap().unwrap();
    assert_eq!(
        (
            leido.embudo.registrados,
            leido.embudo.confirmados,
            leido.embudo.asistieron
        ),
        (2, 2, 1)
    );
    let c = LeerInscritos::contador(&l, e.empresa, ev.producto).await.unwrap();
    assert_eq!((c.llegaron, c.esperados), (2, 3), "con su acompañante");
    let proximos = l
        .de_productos(
            e.empresa,
            &[ev.producto],
            Periodo::Proximos,
            hora(0),
            Limite::desde(None),
        )
        .await
        .unwrap();
    assert_eq!(proximos.len(), 1);
    assert!(
        l.de_productos(
            e.empresa,
            &[ev.producto],
            Periodo::Realizados,
            hora(0),
            Limite::desde(None)
        )
        .await
        .unwrap()
        .is_empty()
    );
    let realizados = l
        .de_productos(
            e.empresa,
            &[ev.producto],
            Periodo::Realizados,
            hora(1000),
            Limite::desde(None),
        )
        .await
        .unwrap();
    assert_eq!(realizados.len(), 1, "pasada la fecha, es un evento realizado");
    let r = l.resumen(e.empresa, &[ev.producto], hora(1000)).await.unwrap();
    assert_eq!(
        (
            r.registrados_realizados,
            r.asistieron_realizados,
            r.registrados_proximos
        ),
        (2, 1, 0)
    );
    let codigo = a.inscripcion.codigo().to_string();
    let por_codigo = LeerInscritos::de_puerta(
        &l,
        e.empresa,
        ev.producto,
        Some(&codigo),
        &[],
        Limite::desde(None),
    )
    .await
    .unwrap();
    assert_eq!(por_codigo.len(), 1);
    let por_contacto = LeerInscritos::de_puerta(
        &l,
        e.empresa,
        ev.producto,
        None,
        &[e.contactos[1]],
        Limite::desde(None),
    )
    .await
    .unwrap();
    assert_eq!(por_contacto[0].contacto, e.contactos[1]);
    let asistentes = LeerInscritos::asistentes_de(&l, e.empresa, &[ev.producto])
        .await
        .unwrap();
    assert_eq!(asistentes.len(), 1);
    assert_eq!(asistentes[0].contacto, e.contactos[0]);
}

#[tokio::test]
async fn cada_relacion_del_diseno_es_una_clave_foranea_real() {
    // Compara el diseño (docs/bd/bd.sql) con la base migrada: cada relación de las 6 tablas es una clave foránea compuesta con
    // empresa_id hacia la tabla correcta.
    let Some(b) = bases().await else { return };
    let esperadas = [
        ("eventos", "eventos.eventos", "empresas.empresas"),
        ("eventos", "eventos.eventos", "ventas.productos"),
        ("fechas_evento", "eventos.fechas_evento", "eventos.eventos"),
        ("inscripciones", "eventos.inscripciones", "eventos.fechas_evento"),
        ("inscripciones", "eventos.inscripciones", "contactos.contactos"),
        ("inscripciones", "eventos.inscripciones", "seguimiento.leads"),
        ("inscripciones", "eventos.inscripciones", "ventas.pedido_items"),
        ("lista_espera", "eventos.lista_espera", "eventos.fechas_evento"),
        ("lista_espera", "eventos.lista_espera", "contactos.contactos"),
        ("recordatorios", "eventos.recordatorios", "eventos.fechas_evento"),
        (
            "recordatorios",
            "eventos.recordatorios",
            "conversaciones.plantillas",
        ),
        (
            "recordatorio_envios",
            "eventos.recordatorio_envios",
            "eventos.recordatorios",
        ),
        (
            "recordatorio_envios",
            "eventos.recordatorio_envios",
            "eventos.inscripciones",
        ),
        (
            "recordatorio_envios",
            "eventos.recordatorio_envios",
            "conversaciones.mensajes",
        ),
    ];
    for (nombre, origen, destino) in esperadas {
        let n: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM pg_constraint WHERE contype = 'f' AND conrelid = $1::regclass AND confrelid = $2::regclass",
        )
        .bind(origen)
        .bind(destino)
        .fetch_one(&b.dueno)
        .await
        .unwrap();
        assert!(n >= 1, "{nombre}: falta la clave foránea de {origen} a {destino}");
    }
    // Y las que apuntan a otro módulo incluyen empresa_id (dos columnas como mínimo).
    let simples: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pg_constraint c WHERE c.contype = 'f' AND c.conrelid::regclass::text LIKE 'eventos.%'
           AND c.confrelid::regclass::text <> 'empresas.empresas' AND array_length(c.conkey, 1) < 2 AND c.conrelid::regclass::text <> 'eventos.auditoria'",
    )
    .fetch_one(&b.dueno)
    .await
    .unwrap();
    assert_eq!(simples, 0, "ninguna relación entre tablas sin empresa_id");
}

#[tokio::test]
async fn las_inscripciones_de_pago_de_varios_eventos_salen_en_una_consulta_con_su_separacion() {
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 3).await;
    let pago = crear_evento(&b, &e, "Taller de pago", 28_000, None).await;
    let gratis = crear_evento(&b, &e, "Webinar", 0, None).await;
    let w = escritura(&b);
    let a = w
        .inscribir(e.empresa, &autor(), &pedida(&pago, e.contactos[0], 0, false))
        .await
        .unwrap();
    let c = w
        .inscribir(e.empresa, &autor(), &pedida(&pago, e.contactos[1], 0, false))
        .await
        .unwrap();
    w.inscribir(e.empresa, &autor(), &pedida(&gratis, e.contactos[0], 0, true))
        .await
        .unwrap();
    // Se cancela la segunda (su pedido se anula en la misma transacción).
    cancelar_inscripcion(&w, e.empresa, c.id).await;
    let l = lectura(&b);
    let filas =
        LeerInscritos::de_pago_de_eventos(&l, e.empresa, &[pago.producto, gratis.producto], 500, None)
            .await
            .unwrap();
    // Sin la gratuita (no hay pedido); la cancelada sí viene (lo cobrado se devuelve, aclarado 22), primero por ser la más nueva.
    let ids: Vec<_> = filas.iter().map(|f| f.inscrito.id).collect();
    assert_eq!(ids, vec![c.id, a.id]);
    assert_eq!(filas[1].inscrito.pedido_item, a.pedido_item);
    // Por lotes: uno de 1 y el siguiente después del cursor, sin repetir ni saltar.
    let primero = LeerInscritos::de_pago_de_eventos(&l, e.empresa, &[pago.producto], 1, None)
        .await
        .unwrap();
    let cursor = (primero[0].inscrito.registrada_en, primero[0].inscrito.id);
    let segundo = LeerInscritos::de_pago_de_eventos(&l, e.empresa, &[pago.producto], 1, Some(cursor))
        .await
        .unwrap();
    assert_eq!((primero[0].inscrito.id, segundo[0].inscrito.id), (c.id, a.id));
    let separaciones = LeerEventos::separaciones(&l, e.empresa, &[pago.producto, gratis.producto])
        .await
        .unwrap();
    assert_eq!(separaciones.len(), 2);
    assert!(separaciones.iter().all(|(_, p)| *p == 50));
}

/// Los dos intentos de una landing compiten por el mismo cupo. La segunda llamada recupera el pedido original.
#[tokio::test]
async fn repetir_el_lead_del_ultimo_cupo_no_duplica_el_pedido() {
    // Aceptación: 024-A29 024-A56 024-A60
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 2).await;
    let ev = crear_evento(&b, &e, "Taller de prueba", 5000, Some(1)).await;
    let w = escritura(&b);
    let mut p = pedida(&ev, e.contactos[0], 0, false);
    p.lead = Some(eventos_api::LeadId::desde(e.leads[0]));
    let sistema = autor();
    let (a, b2) = tokio::join!(
        w.inscribir(e.empresa, &sistema, &p),
        w.inscribir(e.empresa, &sistema, &p)
    );
    let (a, b2) = (a.unwrap(), b2.unwrap());
    assert_eq!((a.id, a.pedido_item), (b2.id, b2.pedido_item));
    assert!(a.pedido_item.is_some());
    assert_eq!(contar(&b, e.empresa, "ventas.pedidos").await, 1);
    assert_eq!(contar(&b, e.empresa, "eventos.inscripciones").await, 1);
    assert_eq!(contar(&b, e.empresa, "eventos.auditoria").await, 2);
    p.lead = Some(eventos_api::LeadId::desde(e.leads[1]));
    assert!(w.inscribir(e.empresa, &sistema, &p).await.is_err());
}

/// Reproduce #71. Cancelar tras aceptar la oferta libera el cupo para quien sigue, aunque falten horas para vencer.
#[tokio::test]
async fn cancelar_no_reactiva_la_oferta_consumida() {
    // Aceptación: 020-E3 020-E4
    let Some(b) = bases().await else { return };
    let e = entorno(&b, 3).await;
    let ev = con_un_cupo_libre(&b, &e).await;
    let w = escritura(&b);
    let primera = w
        .ofrecer_siguiente(e.empresa, &autor(), ev.fecha, hora(10))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(primera.contacto, e.contactos[1]);
    let mut datos = pedida(&ev, primera.contacto, 0, true);
    datos.ahora = hora(11);
    let h = w.inscribir(e.empresa, &autor(), &datos).await.unwrap();
    cancelar_inscripcion(&w, e.empresa, h.id).await;

    let repetida = w
        .anotar(e.empresa, &autor(), ev.fecha, primera.contacto, hora(12))
        .await;
    assert_eq!(
        repetida.unwrap_err(),
        ErrorGuardar::YaInscrito,
        "cancelar tampoco permite anotar otra vez la oferta usada"
    );
    let siguiente = w
        .ofrecer_siguiente(e.empresa, &autor(), ev.fecha, hora(12))
        .await
        .unwrap();
    assert_eq!(siguiente.map(|o| o.contacto), Some(e.contactos[2]));
    let cola = LeerEspera::de_evento(&lectura(&b), e.empresa, ev.producto, Limite::desde(None))
        .await
        .unwrap();
    assert_eq!(cola.len(), 1, "la oferta que se usó no vuelve a la cola");
    let r = w
        .anotar(e.empresa, &autor(), ev.fecha, e.contactos[0], hora(13))
        .await;
    assert_eq!(r.unwrap_err(), ErrorGuardar::YaInscrito);
}
