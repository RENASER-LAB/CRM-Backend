//! Aprobar y publicar contra PostgreSQL 18 de prueba (spec 023): la decisión atómica y su carrera, la revisión inmutable, los
//! destinos (únicos y reutilizados), el reclamo del trabajador (solo lo aprobado y a su hora, uno solo a la vez, arriendo vencido),
//! el registro con su intento y su auditoría, las métricas, las vistas y la seguridad por fila con mínimo privilegio.
//!
//! Necesita `TEST_DATABASE_URL` y `TEST_DATABASE_URL_MIGRACIONES`; sin ellas se salta, salvo con `EXIGIR_BD=1`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{AUTOR_DE_PRUEBA, archivo, carrusel, empresa, marca, pool_migrado};
use kernel::{Autor, CanalId, EmpresaId, EventoAuditoria, Limite, MarcaId, MarcasVisibles, UsuarioId};
use plataforma::auditoria::con_id_de_pedido;
use plataforma::bd::transaccion_de;
use publicaciones_application::ports::outbound::*;
use publicaciones_domain::{EstadoDestino, Nota, Ubicacion};
use publicaciones_outbound::{ColaSalidasPg, EscrituraPublicacionesPg, EscrituraSalidaPg, LecturaSalidasPg};
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// Una publicación por aprobar de tres láminas con imagen.
async fn por_aprobar(pool: &PgPool, e: EmpresaId, m: MarcaId) -> PublicacionId {
    let escritura = EscrituraPublicacionesPg::nuevo(pool.clone());
    let nueva = carrusel(e, m, 3);
    escritura.guardar(&nueva).await.unwrap();
    for orden in 1..=3 {
        escritura
            .asignar(e, nueva.id, orden, archivo(pool, e).await, None)
            .await
            .unwrap();
    }
    escritura.dejar_por_aprobar(e, nueva.id, None).await.unwrap();
    nueva.id
}

/// Un canal de la red en la empresa, de la marca dada.
async fn canal(pool: &PgPool, e: EmpresaId, m: Option<MarcaId>, red: &str) -> CanalId {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo, marca_id)
         VALUES ($1, $2, 'Cuenta', $3, $4) RETURNING id",
    )
    .bind(e.valor())
    .bind(red)
    .bind(format!("cuenta-{}", Uuid::new_v4().simple()))
    .bind(m.map(MarcaId::valor))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    CanalId::desde(id)
}

/// Un evento de auditoría del sistema sobre la publicación.
fn evento(e: EmpresaId, accion: &'static str, id: Uuid) -> EventoAuditoria {
    EventoAuditoria::nuevo(e, Autor::sistema(), accion, "publicacion").sobre(id)
}

/// Una empresa con su marca, una publicación por aprobar y un canal de Instagram con su destino en el feed a `hora`.
async fn escenario(
    pool: &PgPool,
    hora: OffsetDateTime,
) -> (EmpresaId, PublicacionId, CanalId, Vec<DestinoGuardado>) {
    let e = empresa(pool).await;
    let m = marca(pool, e).await;
    let p = por_aprobar(pool, e, m).await;
    let c = canal(pool, e, Some(m), "instagram").await;
    let destinos = EscrituraSalidaPg::nuevo(pool.clone())
        .fijar(FijarDestinos {
            empresa: e,
            publicacion: p,
            destinos: vec![DestinoPedido {
                canal: c,
                ubicacion: Ubicacion::Feed,
            }],
            programada_para: hora,
            vistos: None,
            auditoria: evento(e, "fijar_destinos", p.valor()),
        })
        .await
        .unwrap();
    (e, p, c, destinos)
}

/// La aprobación de Coordinación a la hora dada.
fn aprobacion(
    e: EmpresaId,
    p: PublicacionId,
    hora: OffsetDateTime,
    enviada: OffsetDateTime,
    destinos: &[DestinoGuardado],
) -> Aprobacion {
    Aprobacion {
        empresa: e,
        publicacion: p,
        revision: Some(RevisionNueva {
            revisor: UsuarioId::desde(AUTOR_DE_PRUEBA),
            enviada_en: enviada,
            decidida_en: OffsetDateTime::now_utc(),
        }),
        quitar: vec![],
        validados: destinos.iter().map(|d| d.id).collect(),
        vistos: None,
        programada_para: hora,
        auditoria: evento(e, "aprobar", p.valor()),
    }
}

/// Las pruebas que reclaman toman lo vencido de TODAS las empresas: van de a una para no quitarse los destinos entre ellas.
static TURNO_DEL_TRABAJADOR: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Reclama hasta tomar el destino `id` (lo que se toma antes es de corridas viejas) o hasta que no quede nada.
async fn reclamar_el_mio(
    cola: &ColaSalidasPg,
    cuando: OffsetDateTime,
    id: DestinoId,
) -> Option<DestinoReclamado> {
    while let Some(r) = cola.reclamar(cuando, Duration::from_secs(60)).await.unwrap() {
        if r.destino == id {
            return Some(r);
        }
    }
    None
}

/// El código SQLSTATE de un error de la base.
fn codigo(e: &sqlx::Error) -> String {
    e.as_database_error()
        .and_then(|d| d.code().map(|c| c.into_owned()))
        .unwrap_or_default()
}

/// Corre `sql` (con la empresa como $1) en una transacción de la empresa y devuelve el error.
async fn falla(pool: &PgPool, e: EmpresaId, sql: &str) -> sqlx::Error {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(e.valor())
        .execute(&mut *tx)
        .await
        .unwrap_err()
}

/// Cuántas filas de `tabla` ve la empresa `e`.
async fn cuantas(pool: &PgPool, e: EmpresaId, tabla: &str) -> i64 {
    let mut tx = transaccion_de(pool, e).await.unwrap();
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM publicaciones.{tabla} WHERE empresa_id = $1"
    )))
    .bind(e.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

// Aceptación: 023-R15. Dos copias simultáneas de un PUT deben compartir el efecto y la fila de auditoría.
#[tokio::test]
async fn dos_copias_del_mismo_pedido_de_destinos_dejan_un_solo_cambio() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, c, _) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let fijar = FijarDestinos {
        empresa: e,
        publicacion: p,
        destinos: vec![DestinoPedido {
            canal: c,
            ubicacion: Ubicacion::Historia,
        }],
        programada_para: hora,
        vistos: None,
        auditoria: evento(e, "fijar_destinos", p.valor()),
    };
    let (a, b) = tokio::join!(
        con_id_de_pedido("duplicado".into(), escritura.fijar(fijar.clone())),
        con_id_de_pedido("duplicado".into(), escritura.fijar(fijar))
    );
    assert_eq!(a.unwrap(), b.unwrap());
    assert_eq!(
        cuantas(&pool, e, "auditoria").await,
        2,
        "la preparación y un cambio"
    );
}

// Aceptación: 023-R15. Repetir un pedido antiguo no puede deshacer una edición posterior de Coordinación.
#[tokio::test]
async fn repetir_un_cambio_de_reglas_conserva_la_edicion_posterior() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    for (id, valor) in [("primero", true), ("segundo", false), ("primero", true)] {
        con_id_de_pedido(
            id.into(),
            escritura.fijar_formato(e, "imagen", valor, evento(e, "fijar_formato", e.valor())),
        )
        .await
        .unwrap();
        con_id_de_pedido(
            id.into(),
            escritura.fijar_revisar_todo(e, valor, evento(e, "fijar_revisar_todo", e.valor())),
        )
        .await
        .unwrap();
    }
    let actuales = escritura.reglas(e).await.unwrap();
    assert!(!actuales.revisar_todo());
    assert!(!actuales.requiere_formato("imagen"));
    assert_eq!(cuantas(&pool, e, "auditoria").await, 4);
}

// Aceptación: 023-R2
#[tokio::test]
async fn aprobar_deja_estado_revision_destinos_y_auditoria_juntos() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, _, destinos) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let pieza = escritura.pieza(e, p).await.unwrap().unwrap();
    assert!(
        pieza.enviada_a_aprobar_en.is_some(),
        "el agente guarda cuándo quedó por aprobar"
    );
    assert_eq!(pieza.laminas_con_imagen, vec![true, true, true]);
    let destinos = escritura
        .aprobar(aprobacion(
            e,
            p,
            hora,
            pieza.enviada_a_aprobar_en.unwrap(),
            &destinos,
        ))
        .await
        .unwrap();
    assert_eq!(destinos[0].estado, EstadoDestino::Programada);
    let pieza = escritura.pieza(e, p).await.unwrap().unwrap();
    assert_eq!(pieza.estado, publicaciones_domain::Estado::Aprobada);
    assert_eq!(cuantas(&pool, e, "publicacion_revisiones").await, 1);
    assert_eq!(cuantas(&pool, e, "auditoria").await, 2, "fijar y aprobar");
}

// Aceptación: 023-R2, 023-R5. Cambiar el canal después de validarlo exige una nueva decisión.
#[tokio::test]
async fn no_libera_un_destino_que_no_se_valido() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, _, destinos) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let pieza = escritura.pieza(e, p).await.unwrap().unwrap();
    let orden = aprobacion(e, p, hora, pieza.enviada_a_aprobar_en.unwrap(), &destinos);
    let nuevos = escritura
        .fijar(FijarDestinos {
            empresa: e,
            publicacion: p,
            destinos: vec![DestinoPedido {
                canal: canal(&pool, e, None, "facebook").await,
                ubicacion: Ubicacion::Feed,
            }],
            programada_para: hora,
            vistos: None,
            auditoria: evento(e, "fijar_destinos", p.valor()),
        })
        .await
        .unwrap();
    assert_eq!(
        escritura.aprobar(orden).await,
        Err(ErrorDecidir::DestinosCambiados)
    );
    let actual = escritura.pieza(e, p).await.unwrap().unwrap();
    assert_eq!(actual.estado, publicaciones_domain::Estado::PorAprobar);
    assert_eq!(actual.destinos, nuevos);
    assert_eq!(cuantas(&pool, e, "publicacion_revisiones").await, 0);
    assert_eq!(
        cuantas(&pool, e, "auditoria").await,
        2,
        "solo los dos cambios de destinos"
    );
}

// Aceptación: 023-R1
#[tokio::test]
async fn dos_decisiones_a_la_vez_gana_una() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, _, destinos) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let enviada = escritura
        .pieza(e, p)
        .await
        .unwrap()
        .unwrap()
        .enviada_a_aprobar_en
        .unwrap();
    let devolucion = Devolucion {
        empresa: e,
        publicacion: p,
        revision: RevisionNueva {
            revisor: UsuarioId::desde(AUTOR_DE_PRUEBA),
            enviada_en: enviada,
            decidida_en: OffsetDateTime::now_utc(),
        },
        nota: Nota::nueva("Cambia la foto").unwrap(),
        auditoria: evento(e, "devolver", p.valor()),
    };
    let (a, d) = tokio::join!(
        escritura.aprobar(aprobacion(e, p, hora, enviada, &destinos)),
        escritura.devolver(devolucion)
    );
    assert_eq!(
        [a.is_ok(), d.is_ok()].iter().filter(|x| **x).count(),
        1,
        "gana una: {a:?} {d:?}"
    );
    assert!(matches!(a.err().or(d.err()), Some(ErrorDecidir::YaDecidida)));
    assert_eq!(cuantas(&pool, e, "publicacion_revisiones").await, 1);
}

// Aceptación: 023-R2 — si algo falla a mitad, nada queda (la revisión de una persona que no existe rompe la transacción).
#[tokio::test]
async fn aprobar_es_atomico() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, _, destinos) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let mut a = aprobacion(e, p, hora, OffsetDateTime::now_utc(), &destinos);
    a.revision.as_mut().unwrap().revisor = UsuarioId::desde(Uuid::new_v4());
    assert!(matches!(
        escritura.aprobar(a).await,
        Err(ErrorDecidir::Almacen(_))
    ));
    let pieza = escritura.pieza(e, p).await.unwrap().unwrap();
    assert_eq!(pieza.estado, publicaciones_domain::Estado::PorAprobar);
    assert_eq!(cuantas(&pool, e, "publicacion_revisiones").await, 0);
}

// Seguridad: 023-R4 — una revisión es un registro: crm_app no la cambia ni la borra, y devolver exige nota (CHECK).
#[tokio::test]
async fn la_revision_no_se_cambia_ni_se_borra_y_devuelta_lleva_nota() {
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    for sql in [
        "UPDATE publicaciones.publicacion_revisiones SET nota = 'x' WHERE empresa_id = $1",
        "DELETE FROM publicaciones.publicacion_revisiones WHERE empresa_id = $1",
    ] {
        assert_eq!(codigo(&falla(&pool, e, sql).await), "42501", "{sql}");
    }
    let m = marca(&pool, e).await;
    let p = por_aprobar(&pool, e, m).await;
    let sql = format!(
        "INSERT INTO publicaciones.publicacion_revisiones (empresa_id, publicacion_id, revisor_id, decision, nota, enviada_en, decidida_en)
         VALUES ($1, '{p}', '{AUTOR_DE_PRUEBA}', 'devuelta', '  ', now(), now())"
    );
    assert_eq!(codigo(&falla(&pool, e, &sql).await), "23514");
}

// Aceptación: 023-R10
#[tokio::test]
async fn un_destino_es_unico_y_volver_a_pedirlo_reutiliza_su_fila() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, c, antes) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let fijar = |destinos: Vec<DestinoPedido>| FijarDestinos {
        empresa: e,
        publicacion: p,
        destinos,
        programada_para: hora,
        vistos: None,
        auditoria: evento(e, "fijar_destinos", p.valor()),
    };
    let historia = DestinoPedido {
        canal: c,
        ubicacion: Ubicacion::Historia,
    };
    let feed = DestinoPedido {
        canal: c,
        ubicacion: Ubicacion::Feed,
    };
    let d = escritura.fijar(fijar(vec![historia])).await.unwrap();
    assert_eq!(
        d.iter().map(|x| x.estado).collect::<Vec<_>>(),
        vec![EstadoDestino::Cancelada, EstadoDestino::Programada]
    );
    let d = escritura.fijar(fijar(vec![feed, historia])).await.unwrap();
    assert_eq!(d.len(), 2, "no se duplica");
    assert_eq!(d[0].id, antes[0].id, "el feed cancelado vuelve con la misma fila");
    assert!(d.iter().all(|x| x.estado == EstadoDestino::Programada));
}

// Aceptación: 023-R1
#[tokio::test]
async fn fijar_no_pisa_la_hora_que_otra_persona_cambio_aunque_la_fila_sea_la_misma() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, c, abiertos) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let visto = |d: &DestinoGuardado| DestinoVisto {
        id: d.id,
        programada_para: d.programada_para.unwrap(),
    };
    let fijar = |mas: i64, vistos: Option<Vec<DestinoVisto>>| FijarDestinos {
        empresa: e,
        publicacion: p,
        destinos: vec![DestinoPedido {
            canal: c,
            ubicacion: Ubicacion::Feed,
        }],
        programada_para: hora + time::Duration::hours(mas),
        vistos,
        auditoria: evento(e, "fijar_destinos", p.valor()),
    };
    // Dos personas abren lo mismo y guardan a la vez: queda solo lo de una.
    let vistos = Some(vec![visto(&abiertos[0])]);
    let (a, b) = tokio::join!(
        escritura.fijar(fijar(1, vistos.clone())),
        escritura.fijar(fijar(2, vistos.clone()))
    );
    let (gano, perdio) = if a.is_ok() { (a, b) } else { (b, a) };
    let gano = gano.unwrap();
    assert_eq!(perdio.unwrap_err(), ErrorDestinos::DestinosCambiados);
    assert_eq!(
        gano[0].id, abiertos[0].id,
        "la fila es la misma: el id no avisa del cambio"
    );
    let guardada = escritura.pieza(e, p).await.unwrap().unwrap();
    assert_eq!(guardada.destinos, gano, "lo que perdió no dejó nada");
    // Con lo que hay ahora sí, y repetir el mismo pedido responde lo mismo aunque ya cambió.
    let ahora = fijar(3, Some(vec![visto(&gano[0])]));
    let primera = con_id_de_pedido("vistos".into(), escritura.fijar(ahora.clone()))
        .await
        .unwrap();
    let repetida = con_id_de_pedido("vistos".into(), escritura.fijar(ahora))
        .await
        .unwrap();
    assert_eq!(repetida, primera);
}

// Aceptación: 023-R1
#[tokio::test]
async fn aprobar_no_pisa_la_hora_que_cambio_despues_de_leer_la_pieza() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, c, abiertos) = escenario(&pool, hora).await;
    let escritura = EscrituraSalidaPg::nuevo(pool.clone());
    let vistos = |d: &[DestinoGuardado]| {
        let v = d.iter().map(|d| DestinoVisto {
            id: d.id,
            programada_para: d.programada_para.unwrap(),
        });
        Some(v.collect())
    };
    // La aprobación ya leyó y validó la pieza; antes de que entre su transacción, otra persona cambia solo la hora.
    let mut aprobacion = aprobacion(e, p, hora, OffsetDateTime::now_utc(), &abiertos);
    aprobacion.vistos = vistos(&abiertos);
    let cambiados = escritura
        .fijar(FijarDestinos {
            empresa: e,
            publicacion: p,
            destinos: vec![DestinoPedido {
                canal: c,
                ubicacion: Ubicacion::Feed,
            }],
            programada_para: hora + time::Duration::hours(2),
            vistos: vistos(&abiertos),
            auditoria: evento(e, "fijar_destinos", p.valor()),
        })
        .await
        .unwrap();
    assert_eq!(cambiados[0].id, abiertos[0].id);
    let r = escritura.aprobar(aprobacion.clone()).await;
    assert_eq!(r.unwrap_err(), ErrorDecidir::DestinosCambiados);
    let pieza = escritura.pieza(e, p).await.unwrap().unwrap();
    assert_eq!(pieza.estado, publicaciones_domain::Estado::PorAprobar);
    assert_eq!(
        pieza.destinos, cambiados,
        "queda la hora que puso la otra persona"
    );
    // Al releerla, sí.
    aprobacion.vistos = vistos(&cambiados);
    escritura.aprobar(aprobacion).await.unwrap();
}

// Seguridad: 023-R21 — un destino no apunta al canal de otra empresa (clave foránea compuesta).
#[tokio::test]
async fn un_destino_no_usa_el_canal_de_otra_empresa() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(2);
    let (e, p, _, _) = escenario(&pool, hora).await;
    let otra = empresa(&pool).await;
    let ajeno = canal(&pool, otra, None, "instagram").await;
    let r = EscrituraSalidaPg::nuevo(pool.clone())
        .fijar(FijarDestinos {
            empresa: e,
            publicacion: p,
            destinos: vec![DestinoPedido {
                canal: ajeno,
                ubicacion: Ubicacion::Feed,
            }],
            programada_para: hora,
            vistos: None,
            auditoria: evento(e, "fijar_destinos", p.valor()),
        })
        .await;
    assert!(matches!(r, Err(ErrorDestinos::Almacen(_))), "{r:?}");
}

// Aceptación: 023-R11
#[tokio::test]
async fn el_trabajador_solo_reclama_lo_aprobado_y_a_su_hora() {
    let Some(pool) = pool_migrado().await else { return };
    let _turno = TURNO_DEL_TRABAJADOR.lock().await;
    let cola = ColaSalidasPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    let (e, p, _, destinos) = escenario(&pool, ahora + time::Duration::minutes(10)).await;
    let id = destinos[0].id;
    // Por aprobar: aunque su hora venza, no sale.
    assert!(
        reclamar_el_mio(&cola, ahora + time::Duration::hours(1), id)
            .await
            .is_none()
    );
    EscrituraSalidaPg::nuevo(pool.clone())
        .aprobar(aprobacion(
            e,
            p,
            ahora + time::Duration::minutes(10),
            ahora,
            &destinos,
        ))
        .await
        .unwrap();
    // Aprobado, pero aún no es su hora.
    assert!(reclamar_el_mio(&cola, ahora, id).await.is_none());
    let tomado = reclamar_el_mio(&cola, ahora + time::Duration::minutes(11), id)
        .await
        .unwrap();
    assert_eq!(tomado.intentos, 1);
    assert!(
        reclamar_el_mio(&cola, ahora + time::Duration::minutes(11), id)
            .await
            .is_none(),
        "ya está tomado"
    );
}

// Aceptación: 023-R12
#[tokio::test]
async fn dos_reclamos_a_la_vez_no_toman_el_mismo_y_el_arriendo_vence() {
    let Some(pool) = pool_migrado().await else { return };
    let _turno = TURNO_DEL_TRABAJADOR.lock().await;
    let cola = ColaSalidasPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    let (e, p, _, destinos) = escenario(&pool, ahora + time::Duration::seconds(30)).await;
    EscrituraSalidaPg::nuevo(pool.clone())
        .aprobar(aprobacion(
            e,
            p,
            ahora + time::Duration::seconds(30),
            ahora,
            &destinos,
        ))
        .await
        .unwrap();
    let cuando = ahora + time::Duration::days(3650);
    let mut tomados = Vec::new();
    loop {
        let (a, b) = tokio::join!(
            cola.reclamar(cuando, Duration::from_secs(60)),
            cola.reclamar(cuando, Duration::from_secs(60))
        );
        let ronda: Vec<_> = [a.unwrap(), b.unwrap()].into_iter().flatten().collect();
        if ronda.is_empty() {
            break;
        }
        tomados.extend(ronda.into_iter().map(|r| r.destino));
    }
    assert_eq!(
        tomados.iter().filter(|d| **d == destinos[0].id).count(),
        1,
        "una sola vez"
    );
    let vencidos = cola
        .arriendos_vencidos(cuando + time::Duration::minutes(2), 1000)
        .await
        .unwrap();
    assert!(vencidos.iter().any(|v| v.destino == destinos[0].id));
}

// Aceptación: 023-R9, 023-R16
#[tokio::test]
async fn registrar_guarda_el_estado_el_intento_y_la_auditoria_y_solo_si_no_cambio() {
    let Some(pool) = pool_migrado().await else { return };
    let _turno = TURNO_DEL_TRABAJADOR.lock().await;
    let cola = ColaSalidasPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    let (e, p, _, destinos) = escenario(&pool, ahora).await;
    EscrituraSalidaPg::nuevo(pool.clone())
        .aprobar(aprobacion(e, p, ahora, ahora, &destinos))
        .await
        .unwrap();
    let d = destinos[0].id;
    let tomado = reclamar_el_mio(&cola, ahora + time::Duration::days(3650), d)
        .await
        .unwrap();
    let registro = |desde, hacia, error: Option<&str>| Registro {
        empresa: e,
        destino: d,
        version: tomado.version,
        desde,
        hacia,
        ahora,
        id_externo: None,
        enlace: None,
        detalle: None,
        error: error.map(str::to_owned),
        siguiente_intento_en: None,
        descontar_intento: false,
        intento: Some(IntentoNuevo {
            modo: "simulado",
            solicitud: json!({"clave": d.valor()}),
            respuesta: json!({"resultado": "rechazada"}),
        }),
        auditoria: evento(e, "publicar", d.valor()),
    };
    assert!(
        cola.registrar(registro(
            EstadoDestino::Publicando,
            EstadoDestino::Fallida,
            Some("rechazada")
        ))
        .await
        .unwrap()
    );
    assert!(
        !cola
            .registrar(registro(
                EstadoDestino::Publicando,
                EstadoDestino::Fallida,
                Some("x")
            ))
            .await
            .unwrap(),
        "ya cambió"
    );
    assert_eq!(cuantas(&pool, e, "destino_intentos").await, 1);
    assert_eq!(tomado.intentos, 1);
    let vista = LecturaSalidasPg::nuevo(pool.clone())
        .salida(e, p, &MarcasVisibles::Todas, "America/Lima")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            vista.destinos[0].estado.as_str(),
            vista.destinos[0].error.as_deref()
        ),
        ("fallida", Some("rechazada"))
    );
}

/// Un registro mínimo del destino leído en `r`, sin intento.
fn cierre(
    r: &DestinoReclamado,
    desde: EstadoDestino,
    hacia: EstadoDestino,
    ahora: OffsetDateTime,
) -> Registro {
    Registro {
        empresa: r.empresa,
        destino: r.destino,
        version: r.version,
        desde,
        hacia,
        ahora,
        id_externo: (hacia == EstadoDestino::Publicada).then(|| "sim-1".into()),
        enlace: None,
        detalle: None,
        error: None,
        siguiente_intento_en: (hacia == EstadoDestino::Reintento).then_some(ahora),
        descontar_intento: false,
        intento: None,
        auditoria: evento(r.empresa, "publicar", r.destino.valor()),
    }
}

// Aceptación: 023-R12 (issue #91)
#[tokio::test]
async fn una_respuesta_o_una_recuperacion_atrasada_no_pisa_la_toma_de_otro() {
    use EstadoDestino::{Publicada, Publicando, Reintento, SinConfirmar};
    let Some(pool) = pool_migrado().await else { return };
    let _turno = TURNO_DEL_TRABAJADOR.lock().await;
    let cola = ColaSalidasPg::nuevo(pool.clone());
    let ahora = OffsetDateTime::now_utc();
    let (e, p, _, destinos) = escenario(&pool, ahora).await;
    EscrituraSalidaPg::nuevo(pool.clone())
        .aprobar(aprobacion(e, p, ahora, ahora, &destinos))
        .await
        .unwrap();
    let d = destinos[0].id;
    let cuando = ahora + time::Duration::days(3650);
    let a = reclamar_el_mio(&cola, cuando, d).await.unwrap();
    // El arriendo de A vence: se recupera, se verifica que no salió y vuelve a la cola.
    let tarde = cuando + time::Duration::minutes(2);
    let vencidos = cola.arriendos_vencidos(tarde, 1000).await.unwrap();
    let vencido = vencidos.into_iter().find(|v| v.destino == d).unwrap();
    assert!(
        cola.registrar(cierre(&vencido, Publicando, SinConfirmar, tarde))
            .await
            .unwrap()
    );
    let dudosos = cola.por_verificar(tarde, 1000).await.unwrap();
    let dudoso = dudosos.into_iter().find(|v| v.destino == d).unwrap();
    assert!(
        cola.registrar(cierre(&dudoso, SinConfirmar, Reintento, tarde))
            .await
            .unwrap()
    );
    let b = reclamar_el_mio(&cola, tarde, d).await.unwrap();
    let auditadas = cuantas(&pool, e, "auditoria").await;

    assert!(
        !cola
            .registrar(cierre(&a, Publicando, Publicada, tarde))
            .await
            .unwrap(),
        "la respuesta de A"
    );
    assert!(
        !cola
            .registrar(cierre(&vencido, Publicando, SinConfirmar, tarde))
            .await
            .unwrap(),
        "la recuperación"
    );
    assert_eq!(
        cuantas(&pool, e, "auditoria").await,
        auditadas,
        "sin rastro de lo que no pasó"
    );
    assert!(
        cola.registrar(cierre(&b, Publicando, Publicada, tarde))
            .await
            .unwrap(),
        "B sigue siendo el dueño"
    );
}

// Aceptación: 023-R19
#[tokio::test]
async fn medir_dos_veces_el_mismo_dia_reemplaza_la_fila_y_las_cifras_no_son_negativas() {
    let Some(pool) = pool_migrado().await else { return };
    let ahora = OffsetDateTime::now_utc();
    let (e, _, c, destinos) = escenario(&pool, ahora).await;
    let cola = ColaSalidasPg::nuevo(pool.clone());
    let d = DestinoPorMedir {
        empresa: e,
        destino: destinos[0].id,
        canal: c,
        id_externo: "sim-x".into(),
    };
    for alcance in [10, 20] {
        let m = Metricas {
            alcance,
            visualizaciones: 1,
            interacciones: 1,
            clics: 1,
        };
        cola.guardar_metricas(&d, ahora.date(), m).await.unwrap();
    }
    let vistas = LecturaSalidasPg::nuevo(pool.clone())
        .metricas(e, d.destino, &MarcasVisibles::Todas)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(vistas.len(), 1);
    assert_eq!(vistas[0].alcance, 20);
    let sql = format!(
        "INSERT INTO publicaciones.destino_metricas VALUES ($1, '{}', '2026-01-01', -1, 0, 0, 0)",
        d.destino
    );
    assert_eq!(codigo(&falla(&pool, e, &sql).await), "23514");
}

// Aceptación: 023-R21
// Seguridad: 023-R21 — RLS por empresa, el trabajador solo ve con app.trabajador y crm_app no borra nada.
#[tokio::test]
async fn cada_empresa_ve_lo_suyo_y_nadie_borra() {
    let Some(pool) = pool_migrado().await else { return };
    let ahora = OffsetDateTime::now_utc();
    let (e, _, _, _) = escenario(&pool, ahora).await;
    let otra = empresa(&pool).await;
    assert_eq!(cuantas(&pool, e, "publicacion_destinos").await, 1);
    let mut tx = transaccion_de(&pool, otra).await.unwrap();
    let ajenas: i64 =
        sqlx::query_scalar("SELECT count(*) FROM publicaciones.publicacion_destinos WHERE empresa_id = $1")
            .bind(e.valor())
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(ajenas, 0, "otra empresa no las ve");
    let sin_nada: i64 = sqlx::query_scalar("SELECT count(*) FROM publicaciones.publicacion_destinos")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sin_nada, 0, "sin empresa ni app.trabajador no se ve nada");
    for sql in [
        "DELETE FROM publicaciones.publicacion_destinos WHERE empresa_id = $1",
        "DELETE FROM publicaciones.destino_intentos WHERE empresa_id = $1",
        "DELETE FROM publicaciones.destino_metricas WHERE empresa_id = $1",
        "DELETE FROM publicaciones.aprobacion_formatos WHERE empresa_id = $1",
        "UPDATE publicaciones.destino_intentos SET estado = 'x' WHERE empresa_id = $1",
        "UPDATE publicaciones.publicacion_destinos SET canal_id = canal_id WHERE empresa_id = $1",
    ] {
        assert_eq!(codigo(&falla(&pool, e, sql).await), "42501", "{sql}");
    }
}

// Aceptación: 023-R20
#[tokio::test]
async fn el_calendario_lo_que_no_salio_y_las_reglas_se_leen_por_sql() {
    let Some(pool) = pool_migrado().await else { return };
    let hora = OffsetDateTime::now_utc() + time::Duration::hours(5);
    let (e, p, _, _) = escenario(&pool, hora).await;
    let lectura = LecturaSalidasPg::nuevo(pool.clone());
    let filas = lectura
        .calendario(
            e,
            hora - time::Duration::hours(1),
            hora + time::Duration::hours(1),
            &MarcasVisibles::Todas,
            "America/Lima",
            Limite::desde(None),
        )
        .await
        .unwrap();
    assert_eq!(filas.len(), 1);
    assert_eq!(filas[0].publicacion, p);
    let lima = hora.to_offset(time::UtcOffset::from_hms(-5, 0, 0).unwrap());
    assert_eq!(
        filas[0].hora_local,
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}",
            lima.year(),
            u8::from(lima.month()),
            lima.day(),
            lima.hour(),
            lima.minute()
        )
    );
    let ninguna = lectura
        .calendario(
            e,
            hora - time::Duration::hours(1),
            hora + time::Duration::hours(1),
            &MarcasVisibles::Solo(vec![]),
            "America/Lima",
            Limite::desde(None),
        )
        .await
        .unwrap();
    assert!(ninguna.is_empty(), "sin marcas visibles no se ve nada");
    assert!(
        lectura
            .no_salieron(e, &MarcasVisibles::Todas, "America/Lima", Limite::desde(None))
            .await
            .unwrap()
            .is_empty()
    );
    EscrituraSalidaPg::nuevo(pool.clone())
        .fijar_formato(e, "flyer", false, evento(e, "fijar_formato", e.valor()))
        .await
        .unwrap();
    assert_eq!(
        lectura.reglas(e).await.unwrap(),
        (None, vec![("flyer".to_owned(), false)])
    );
}
