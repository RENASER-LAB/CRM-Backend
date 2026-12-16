//! Crear una empresa deja también sus 5 roles base. Lo orquesta `apps/api` (la raíz de composición) sin eventos y sin que
//! empresas conozca a usuarios: envuelve los comandos de empresas y, después de crear, le pide los roles a usuarios por
//! su API pública ([`AsegurarRolesBase`]).

use empresas_api::ConsultaEmpresas;
use empresas_application::{
    ComandosEmpresas, CrearEmpresa, EditarEmpresa, EmpresaVista, ErrorEmpresas, ServicioConsultasEmpresas,
};
use empresas_outbound::LecturaEmpresasPg;
use kernel::{Actor, EmpresaId, ErrorAlmacen, Limite};
use sqlx::PgPool;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use usuarios_api::AsegurarRolesBase;
use usuarios_application::ServicioComandosUsuarios;
use usuarios_outbound::{EmpresasPorApi, EscrituraUsuariosPg};

/// Cuántas empresas se piden por página a la API de empresas al recorrerlas.
const EMPRESAS_POR_PAGINA: u16 = 100;

/// Lo más que puede tardar una vuelta del trabajo: pasado ese tiempo se corta y se deja una traza. Es fijo y no depende
/// del intervalo: las vueltas ya van una tras otra (la espera viene después), y un intervalo corto no debe dejar sin
/// recorrer a las últimas empresas.
pub(crate) const TOPE_DE_UNA_VUELTA: Duration = Duration::from_secs(30);

/// Los comandos de empresas, más los roles base al crear. `crear` es la única que cambia; las demás pasan tal cual.
pub struct ComandosEmpresasConRolesBase<C, R> {
    comandos: Arc<C>,
    roles: Arc<R>,
}

impl<C, R> ComandosEmpresasConRolesBase<C, R> {
    pub fn nuevo(comandos: Arc<C>, roles: Arc<R>) -> Self {
        Self { comandos, roles }
    }
}

impl<C, R> ComandosEmpresas for ComandosEmpresasConRolesBase<C, R>
where
    C: ComandosEmpresas,
    R: AsegurarRolesBase,
{
    /// Crea la empresa con los comandos de empresas y después pide sus roles con [`AsegurarRolesBase`], que es
    /// idempotente. Si los roles fallan, la empresa ya existe: se deja una traza con su id y se responde el error del
    /// almacén; no se reintenta la creación (daría «slug repetido»). Los roles que falten los completa en segundo plano
    /// [`completar_roles_cada`] (en menos de un intervalo, sin reiniciar).
    async fn crear(&self, actor: &Actor, datos: CrearEmpresa) -> Result<EmpresaVista, ErrorEmpresas> {
        let vista = self.comandos.crear(actor, datos).await?;
        self.roles.asegurar_roles_base(vista.id).await.map_err(|e| {
            tracing::error!(empresa = %vista.id, error = %e, "la empresa se creó pero sus roles base no");
            ErrorEmpresas::Almacen(e)
        })?;
        Ok(vista)
    }

    /// Pasa a [`ComandosEmpresas::editar`] sin cambios.
    async fn editar(
        &self,
        actor: &Actor,
        id: EmpresaId,
        datos: EditarEmpresa,
    ) -> Result<EmpresaVista, ErrorEmpresas> {
        self.comandos.editar(actor, id, datos).await
    }

    /// Pasa a [`ComandosEmpresas::suspender`] sin cambios.
    async fn suspender(&self, actor: &Actor, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        self.comandos.suspender(actor, id).await
    }

    /// Pasa a [`ComandosEmpresas::activar`] sin cambios.
    async fn activar(&self, actor: &Actor, id: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
        self.comandos.activar(actor, id).await
    }
}

/// Pide los roles base de **todas** las empresas, sin que usuarios lea las tablas de empresas (ARCH-04): recorre las
/// empresas por páginas con [`ConsultaEmpresas::ids`] y a cada una le pide sus roles a usuarios por su API pública
/// ([`AsegurarRolesBase`], idempotente). Cada empresa es una transacción breve de usuarios bajo la seguridad por fila de
/// siempre. Si una falla, se deja una traza con su id, se sigue con las demás y al final se devuelve un error. Cuesta unas
/// 4 idas a la base por empresa en cada vuelta (spec 007).
async fn completar_todas<C, R>(empresas: &C, roles: &R) -> Result<(), ErrorAlmacen>
where
    C: ConsultaEmpresas,
    R: AsegurarRolesBase,
{
    let limite = Limite::desde(Some(EMPRESAS_POR_PAGINA));
    let (mut despues, mut fallidas) = (None, 0_usize);
    loop {
        let pagina = empresas.ids(despues, limite).await?;
        for id in &pagina {
            if let Err(e) = roles.asegurar_roles_base(*id).await {
                tracing::warn!(empresa = %id, error = %e, "no se pudieron completar los roles base de la empresa");
                fallidas += 1;
            }
        }
        match pagina.last() {
            Some(ultima) if pagina.len() >= usize::from(EMPRESAS_POR_PAGINA) => despues = Some(*ultima),
            _ => break,
        }
    }
    match fallidas {
        0 => Ok(()),
        n => Err(ErrorAlmacen::Interno(format!(
            "{n} empresa(s) quedaron sin completar sus roles base"
        ))),
    }
}

/// Una vuelta completa con los servicios armados sobre `pool` (el de la app, `crm_app`): empresas por su API de
/// consulta y usuarios por su servicio de comandos, que implementa [`AsegurarRolesBase`]. La usan el trabajo en segundo
/// plano y las pruebas.
pub async fn completar_roles_ahora(pool: &PgPool) -> Result<(), ErrorAlmacen> {
    let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
        pool.clone(),
    )));
    let usuarios = ServicioComandosUsuarios::nuevo(
        EscrituraUsuariosPg::nuevo(pool.clone()),
        EmpresasPorApi(Arc::clone(&empresas)),
    );
    completar_todas(empresas.as_ref(), &usuarios).await
}

/// Hace una vuelta de `accion` y después espera `intervalo`, y repite hasta que `apagado` cambie (o su emisor
/// desaparezca). La primera vuelta es de inmediato: completa al arrancar lo que haya quedado pendiente. Es una sola
/// tarea, sin trabajo sin límite (ARCH-07): una vuelta a la vez, cada una con tope de tiempo, y se cancela en cuanto
/// llega el apagado, aun a mitad de una vuelta. Una falla o un tiempo agotado quedan en las trazas y la tarea sigue con
/// la próxima vuelta.
async fn repetir<F, Fut>(
    intervalo: Duration,
    tope: Duration,
    mut apagado: watch::Receiver<bool>,
    mut accion: F,
) where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<(), ErrorAlmacen>>,
{
    while !*apagado.borrow() {
        tokio::select! {
            _ = apagado.changed() => break,
            vuelta = tokio::time::timeout(tope, accion()) => match vuelta {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tracing::warn!(error = %e, "no se pudieron completar los roles base; se reintenta"),
                Err(_) => tracing::warn!(?tope, "completar los roles base tardó demasiado; se reintenta"),
            },
        }
        tokio::select! {
            _ = apagado.changed() => break,
            () = tokio::time::sleep(intervalo) => {}
        }
    }
}

/// Lanza la tarea que, al arrancar y después cada `intervalo`, completa los roles base de las empresas que no los tengan
/// con [`completar_roles_ahora`]. Recupera la empresa cuyos roles fallaron al crearla ([`ComandosEmpresasConRolesBase`])
/// sin reiniciar el servicio, y completa las que ya existían antes de que los roles se crearan al crear la empresa. Se
/// apaga con el mismo aviso de apagado que el servidor; quien la lanza espera el `JoinHandle`.
pub fn completar_roles_cada(
    pool: PgPool,
    intervalo: Duration,
    apagado: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(repetir(intervalo, TOPE_DE_UNA_VUELTA, apagado, move || {
        let pool = pool.clone();
        async move { completar_roles_ahora(&pool).await }
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    use kernel::Version;
    use std::sync::Mutex;
    use time::OffsetDateTime;

    /// Comandos de empresas de mentira: `crear` devuelve siempre la misma empresa; los demás no se usan.
    struct Falsos;

    impl ComandosEmpresas for Falsos {
        async fn crear(&self, _: &Actor, _: CrearEmpresa) -> Result<EmpresaVista, ErrorEmpresas> {
            Ok(EmpresaVista {
                id: EmpresaId::desde(uuid::Uuid::from_u128(7)),
                nombre: "Renaser".into(),
                slug: "renaser".into(),
                ruc: None,
                zona_horaria: "America/Lima".into(),
                estado: "activa",
                version: Version(1),
                creado_en: OffsetDateTime::UNIX_EPOCH,
            })
        }
        async fn editar(
            &self,
            _: &Actor,
            _: EmpresaId,
            _: EditarEmpresa,
        ) -> Result<EmpresaVista, ErrorEmpresas> {
            Err(ErrorEmpresas::NoExiste)
        }
        async fn suspender(&self, _: &Actor, _: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
            Err(ErrorEmpresas::NoExiste)
        }
        async fn activar(&self, _: &Actor, _: EmpresaId) -> Result<EmpresaVista, ErrorEmpresas> {
            Err(ErrorEmpresas::NoExiste)
        }
    }

    /// Usuarios de mentira: anota a qué empresas les pidieron los roles y falla si se le dice.
    #[derive(Default)]
    struct RolesFalsos {
        pedidos: Mutex<Vec<EmpresaId>>,
        falla: bool,
    }

    impl AsegurarRolesBase for RolesFalsos {
        async fn asegurar_roles_base(&self, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
            self.pedidos.lock().unwrap().push(empresa);
            if self.falla {
                Err(ErrorAlmacen::NoDisponible)
            } else {
                Ok(())
            }
        }
    }

    fn admin() -> Actor {
        Actor {
            usuario: None,
            admin_plataforma: true,
            membresias: vec![],
        }
    }

    fn datos() -> CrearEmpresa {
        CrearEmpresa {
            nombre: "Renaser".into(),
            slug: "renaser".into(),
            ruc: None,
            zona_horaria: None,
        }
    }

    #[tokio::test]
    async fn al_crear_la_empresa_se_piden_sus_roles_base() {
        let roles = Arc::new(RolesFalsos::default());
        let c = ComandosEmpresasConRolesBase::nuevo(Arc::new(Falsos), Arc::clone(&roles));
        let vista = c.crear(&admin(), datos()).await.unwrap();
        assert_eq!(*roles.pedidos.lock().unwrap(), vec![vista.id]);
    }

    #[tokio::test]
    async fn si_los_roles_fallan_se_dice_y_pedirlos_otra_vez_es_seguro() {
        let roles = Arc::new(RolesFalsos {
            falla: true,
            ..RolesFalsos::default()
        });
        let c = ComandosEmpresasConRolesBase::nuevo(Arc::new(Falsos), Arc::clone(&roles));
        assert_eq!(
            c.crear(&admin(), datos()).await,
            Err(ErrorEmpresas::Almacen(ErrorAlmacen::NoDisponible))
        );
        // El pedido de roles se puede repetir las veces que haga falta: es idempotente (lo prueban los casos de uso).
        assert!(c.crear(&admin(), datos()).await.is_err());
        assert_eq!(roles.pedidos.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn los_demas_comandos_pasan_sin_pedir_roles() {
        let roles = Arc::new(RolesFalsos::default());
        let c = ComandosEmpresasConRolesBase::nuevo(Arc::new(Falsos), Arc::clone(&roles));
        let id = EmpresaId::desde(uuid::Uuid::nil());
        assert_eq!(c.suspender(&admin(), id).await, Err(ErrorEmpresas::NoExiste));
        assert_eq!(c.activar(&admin(), id).await, Err(ErrorEmpresas::NoExiste));
        assert!(roles.pedidos.lock().unwrap().is_empty());
    }

    use std::sync::atomic::{AtomicU32, Ordering};

    const CORTO: Duration = Duration::from_millis(10);

    /// Espera a que `cuenta` llegue a `n`, hasta 5 s.
    async fn esperar(cuenta: &AtomicU32, n: u32) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while cuenta.load(Ordering::SeqCst) < n {
                tokio::time::sleep(CORTO).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn la_tarea_repite_la_accion_y_se_apaga_con_el_aviso() {
        let (avisar, aviso) = watch::channel(false);
        let cuenta = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&cuenta);
        let tarea = tokio::spawn(repetir(CORTO, CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }));
        esperar(&cuenta, 3).await;
        avisar.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), tarea)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn una_falla_no_tumba_la_tarea_que_sigue_con_la_proxima_vuelta() {
        let (avisar, aviso) = watch::channel(false);
        let cuenta = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&cuenta);
        let tarea = tokio::spawn(repetir(CORTO, CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move {
                // La primera vuelta falla, la segunda funciona, la tercera falla...
                if c.fetch_add(1, Ordering::SeqCst).is_multiple_of(2) {
                    Err(ErrorAlmacen::NoDisponible)
                } else {
                    Ok(())
                }
            }
        }));
        esperar(&cuenta, 4).await;
        assert!(!tarea.is_finished());
        avisar.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), tarea)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn una_vuelta_colgada_se_corta_y_no_frena_el_apagado() {
        let (avisar, aviso) = watch::channel(false);
        let cuenta = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&cuenta);
        // Cada vuelta se cuelga para siempre: el tope de tiempo la corta y la tarea sigue viva.
        let tarea = tokio::spawn(repetir(CORTO, CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                std::future::pending::<Result<(), ErrorAlmacen>>().await
            }
        }));
        esperar(&cuenta, 2).await;
        avisar.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), tarea)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn si_el_aviso_ya_estaba_dado_no_hace_ninguna_vuelta() {
        let (_avisar, aviso) = watch::channel(true);
        let cuenta = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&cuenta);
        repetir(CORTO, CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        })
        .await;
        assert_eq!(cuenta.load(Ordering::SeqCst), 0);
    }

    /// Empresas de mentira, ordenadas por id, con la misma paginación que la API real.
    struct EmpresasFalsas(Vec<EmpresaId>);

    impl ConsultaEmpresas for EmpresasFalsas {
        async fn estado(
            &self,
            _: EmpresaId,
        ) -> Result<Option<empresas_api::EstadoEmpresaPublico>, ErrorAlmacen> {
            Ok(None)
        }
        async fn ids(
            &self,
            despues: Option<EmpresaId>,
            limite: Limite,
        ) -> Result<Vec<EmpresaId>, ErrorAlmacen> {
            Ok(self
                .0
                .iter()
                .filter(|id| despues.is_none_or(|d| **id > d))
                .take(usize::from(limite.valor()))
                .copied()
                .collect())
        }
        async fn nombre(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(None)
        }
        async fn zona_horaria(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(None)
        }
    }

    fn empresas(n: u128) -> EmpresasFalsas {
        EmpresasFalsas(
            (1..=n)
                .map(|i| EmpresaId::desde(uuid::Uuid::from_u128(i)))
                .collect(),
        )
    }

    /// Usuarios de mentira que fallan solo para la empresa `mala`, si la hay.
    struct RolesPorEmpresa {
        pedidos: Mutex<Vec<EmpresaId>>,
        mala: Option<EmpresaId>,
    }

    impl AsegurarRolesBase for RolesPorEmpresa {
        async fn asegurar_roles_base(&self, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
            self.pedidos.lock().unwrap().push(empresa);
            if self.mala == Some(empresa) {
                Err(ErrorAlmacen::NoDisponible)
            } else {
                Ok(())
            }
        }
    }

    #[tokio::test]
    async fn completar_todas_recorre_todas_las_empresas_por_paginas_una_sola_vez_cada_una() {
        // 0, 1, justo una página, una de más y varias páginas.
        for n in [0_u128, 1, 100, 101, 250] {
            let usuarios = RolesPorEmpresa {
                pedidos: Mutex::new(vec![]),
                mala: None,
            };
            completar_todas(&empresas(n), &usuarios).await.unwrap();
            let pedidos = usuarios.pedidos.lock().unwrap();
            assert_eq!(*pedidos, empresas(n).0, "con {n} empresas");
        }
    }

    #[tokio::test]
    async fn una_empresa_que_falla_no_frena_a_las_demas_y_la_vuelta_dice_que_fallo() {
        let mala = EmpresaId::desde(uuid::Uuid::from_u128(2));
        let usuarios = RolesPorEmpresa {
            pedidos: Mutex::new(vec![]),
            mala: Some(mala),
        };
        let r = completar_todas(&empresas(5), &usuarios).await;
        assert!(matches!(r, Err(ErrorAlmacen::Interno(m)) if m.starts_with("1 empresa(s)")));
        assert_eq!(
            usuarios.pedidos.lock().unwrap().len(),
            5,
            "las demás se completaron"
        );
    }
}
