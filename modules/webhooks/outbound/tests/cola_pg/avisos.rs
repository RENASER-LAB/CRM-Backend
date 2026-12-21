//! Reservas, retención y proyección de errores de la bandeja global (024-R31 y R32).

use super::{pool_migrado, registro};
use conversaciones_api::{Plataforma, UbicarCanal};
use kernel::{Actor, CanalId, EmpresaId, ErrorAlmacen, Limite, Membresia, Permiso, UsuarioId};
use plataforma::bd;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use webhooks_api::{Aviso, FinDeAviso, ProcesadorDeAvisos, ReprocesarAvisos};
use webhooks_application::{
    Avisos, Canales, ColaDeAvisos, ConfigSalida, Empresas, ErrorAviso, Recibido, RecibirAvisos,
    ServicioAvisos, TrabajadorDeAvisos,
};
use webhooks_outbound::{AvisosPg, CanalesPorApi};

/// Crea el canal en la empresa y consulta su dueño fuera de sesión, sin desactivar RLS.
#[tokio::test]
async fn solo_el_canal_conectado_de_esa_red_identifica_la_empresa() {
    // Aceptación: 024-A63
    // Seguridad: la función da ids para una coincidencia exacta, sin abrir el resto de canales.
    let Some(pool) = pool_migrado().await else { return };
    let dueno = bd::conectar_para_migrar(&std::env::var("TEST_DATABASE_URL_MIGRACIONES").unwrap())
        .await
        .unwrap();
    bd::migrar(
        &dueno,
        usuarios_outbound::migraciones(),
        usuarios_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        contactos_outbound::migraciones(),
        contactos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    dueno.close().await;
    let empresa = registro(&pool).await.empresa;
    let externo = Uuid::now_v7().as_u128().to_string();
    let canal = Uuid::now_v7();
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query(
        "INSERT INTO conversaciones.canales (empresa_id,plataforma,nombre,id_externo,id)
        VALUES ($1,'facebook','Prueba',$2,$4), ($1,'instagram','Otra red',$3,DEFAULT)",
    )
    .bind(empresa.valor())
    .bind(&externo)
    .bind(format!("{externo}1"))
    .bind(canal)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let consulta = conversaciones_outbound::LecturaChatsPg::nuevo(pool.clone());
    assert_eq!(
        consulta
            .empresa_del_canal(Plataforma::Facebook, &externo)
            .await
            .unwrap(),
        Some((empresa, CanalId::desde(canal)))
    );
    let canales = CanalesPorApi(consulta);
    assert_eq!(canales.empresa(&externo).await.unwrap(), Some(empresa));
    assert_eq!(canales.empresa(&format!("{externo}1")).await.unwrap(), None);
    assert_eq!(canales.empresa("%").await.unwrap(), None);
    let visible: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM conversaciones.canales WHERE id_externo=$1)")
            .bind(&externo)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!visible);
    let mut tx = bd::transaccion_de(&pool, empresa).await.unwrap();
    sqlx::query("UPDATE conversaciones.canales SET estado='desconectado' WHERE id_externo=$1")
        .bind(&externo)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(canales.empresa(&externo).await.unwrap(), None);
}

struct Estado(Option<EmpresaId>);
impl Empresas for Estado {
    /// Suspende solo la empresa configurada, antes de enviar a Graph.
    async fn activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(Some(self.0 != Some(empresa)))
    }
}

impl Canales for Estado {
    /// La prueba de la lista no admite resolución de canales.
    async fn empresa(&self, _: &str) -> Result<Option<EmpresaId>, ErrorAlmacen> {
        Err(ErrorAlmacen::NoDisponible)
    }
}

struct Procesador(FinDeAviso);
impl ProcesadorDeAvisos for Procesador {
    /// Simula los resultados sucesivos de Graph y seguimiento.
    async fn procesar(&self, _: &Aviso) -> FinDeAviso {
        self.0
    }
}

/// Genera claves distintas incluso al repetir en la misma base.
fn recibido(empresa: EmpresaId) -> Recibido {
    Recibido {
        empresa: Some(empresa),
        externo: Uuid::now_v7().as_u128().to_string(),
        contenido: r#"{"privado":"NO MOSTRAR"}"#.into(),
    }
}

/// Compara la ruta autorizada con otro tenant y con una persona sin permiso en su propia empresa.
async fn lista(cola: &AvisosPg, empresa: EmpresaId, otra: EmpresaId) {
    // Seguridad: la lista de la empresa no entrega el contenido ni los errores ajenos.
    let s = ServicioAvisos::nuevo(cola.clone(), Estado(None), Estado(None), vec![], String::new());
    let mut actor = Actor {
        usuario: Some(UsuarioId::desde(Uuid::now_v7())),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: "Local".into(),
            marcas: None,
            activa: true,
            permisos: vec![Permiso::AnunciosVer],
        }],
    };
    let limite = Limite::desde(None);
    let pagina = s.listar(&actor, empresa, None, limite).await.unwrap();
    assert_eq!(pagina.datos.len(), 1);
    assert_eq!(pagina.datos[0].motivo, "sin_consentimiento_declarado");
    assert_eq!(pagina.datos[0].intentos, 1);
    assert!(matches!(
        s.listar(&actor, otra, None, limite).await,
        Err(ErrorAviso::Oculto)
    ));
    actor.membresias[0].permisos.clear();
    assert!(matches!(
        s.listar(&actor, empresa, None, limite).await,
        Err(ErrorAviso::SinPermiso)
    ));
}

/// La purga impone el plazo incluso si el reloj del trabajador se adelanta.
async fn retencion(pool: &PgPool, cola: &AvisosPg, empresa: EmpresaId) {
    for dias in [89_i32, 91] {
        sqlx::query(
            "INSERT INTO webhooks.webhooks_recibidos
            (proveedor,id_externo,empresa_id,contenido,recibido_en,error)
            VALUES ('meta',$1,$2,'{}',now()-make_interval(days=>$3),'sin_campana')",
        )
        .bind(Uuid::now_v7().as_u128().to_string())
        .bind(empresa.valor())
        .bind(dias)
        .execute(pool)
        .await
        .unwrap();
    }
    cola.purgar(OffsetDateTime::now_utc() + Duration::days(10))
        .await
        .unwrap();
    let errores = cola.errores(empresa, None, Limite::desde(None)).await.unwrap();
    assert_eq!(errores.len(), 1);
    assert!(errores[0].recibido_en > OffsetDateTime::now_utc() - Duration::days(90));
}

/// Una única secuencia para que dos ensayos no compitan por la cola global.
#[tokio::test]
async fn duplicados_reservas_suspension_y_reproceso_con_retencion() {
    // Aceptación: 024-A36
    // Aceptación: 024-A39
    // Aceptación: 024-A79
    // Aceptación: 024-A80
    let Some(pool) = pool_migrado().await else { return };
    let empresa = registro(&pool).await.empresa;
    let otra = registro(&pool).await.empresa;
    let cola = AvisosPg::nuevo(pool.clone());
    let lote = [recibido(empresa), recibido(otra)];
    tokio::try_join!(
        cola.guardar(&lote),
        cola.guardar(&lote),
        cola.guardar(&lote),
        cola.guardar(&lote),
        cola.guardar(&lote)
    )
    .unwrap();
    let mut t = TrabajadorDeAvisos {
        cola: cola.clone(),
        empresas: Estado(Some(otra)),
        procesador: Procesador(FinDeAviso::SinConsentimiento),
        config: ConfigSalida {
            tope_intentos: 2,
            ..ConfigSalida::default()
        },
    };
    let ahora = OffsetDateTime::now_utc() + Duration::seconds(1);
    assert_eq!(t.una_vuelta(ahora).await.unwrap(), 2);
    assert_eq!(t.una_vuelta(ahora + Duration::days(1)).await.unwrap(), 0);
    assert_eq!(
        cola.errores(otra, None, Limite::desde(None)).await.unwrap()[0].motivo,
        "empresa_suspendida"
    );
    // Aceptación: 024-A82
    lista(&cola, empresa, otra).await;
    cola.reprocesar(otra).await.unwrap();
    assert_eq!(t.una_vuelta(ahora).await.unwrap(), 0);
    // Si guardar la declaración se revierte, nadie puede tomar el aviso que aún espera consentimiento.
    let mut tx = plataforma::bd::transaccion_de(&pool, empresa).await.unwrap();
    webhooks_outbound::reprocesar_en(&mut tx, empresa).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(t.una_vuelta(ahora).await.unwrap(), 0);
    cola.reprocesar(empresa).await.unwrap();
    let mut reservas = cola.tomar(ahora, 1, Duration::seconds(1)).await.unwrap();
    let primera = reservas.pop().unwrap();
    assert_eq!(primera.intento, 1);
    let despues = ahora + Duration::seconds(2);
    let segunda = cola
        .tomar(despues, 1, Duration::seconds(1))
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(segunda.intento, 2);
    cola.concluir(&primera, ahora, None, None).await.unwrap();
    cola.concluir(&segunda, despues, Some("sin_campana"), None)
        .await
        .unwrap();
    assert_eq!(
        cola.errores(empresa, None, Limite::desde(None)).await.unwrap()[0].motivo,
        "sin_campana"
    );
    cola.reprocesar(empresa).await.unwrap();
    t.procesador = Procesador(FinDeAviso::Hecho);
    assert_eq!(t.una_vuelta(despues).await.unwrap(), 1);
    cola.guardar(&lote).await.unwrap();
    assert_eq!(t.una_vuelta(despues).await.unwrap(), 0);
    cruce_con_declaracion(&cola, empresa, despues).await;
    // Aceptación: 024-A81
    retencion(&pool, &cola, empresa).await;
    cola.guardar(&[recibido(otra)]).await.unwrap();
    t.empresas = Estado(None);
    t.procesador = Procesador(FinDeAviso::Reintentar("graph"));
    assert_eq!(t.una_vuelta(despues).await.unwrap(), 1);
    assert_eq!(t.una_vuelta(despues + Duration::seconds(29)).await.unwrap(), 0);
    assert_eq!(t.una_vuelta(despues + Duration::seconds(30)).await.unwrap(), 1);
    assert_eq!(t.una_vuelta(despues + Duration::days(1)).await.unwrap(), 0);
}

/// La declaración puede llegar después de leer la campaña, antes de cerrar el intento.
async fn cruce_con_declaracion(cola: &AvisosPg, empresa: EmpresaId, ahora: OffsetDateTime) {
    // Aceptación: 024-A80
    cola.guardar(&[recibido(empresa)]).await.unwrap();
    let reserva = cola
        .tomar(ahora, 1, Duration::minutes(5))
        .await
        .unwrap()
        .pop()
        .unwrap();
    cola.reprocesar(empresa).await.unwrap();
    // La reserva sigue activa. El segundo trabajador no puede duplicar la entrega en curso.
    assert!(
        cola.tomar(ahora, 1, Duration::minutes(5))
            .await
            .unwrap()
            .is_empty()
    );
    cola.concluir(&reserva, ahora, Some("sin_consentimiento_declarado"), None)
        .await
        .unwrap();
    let nuevas = cola.tomar(ahora, 1, Duration::minutes(5)).await.unwrap();
    assert_eq!(nuevas.len(), 1, "la declaración concurrente no debe perderse");
    assert_eq!(nuevas[0].intento, 1);
    cola.reprocesar(empresa).await.unwrap();
    cola.concluir(&nuevas[0], ahora, None, None).await.unwrap();
    assert!(
        cola.tomar(ahora + Duration::days(1), 1, Duration::minutes(5))
            .await
            .unwrap()
            .is_empty()
    );
}
