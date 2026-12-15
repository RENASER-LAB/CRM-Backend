//! Crear una empresa deja también sus 5 roles base. Lo orquesta `apps/api` (la raíz de composición) sin eventos y sin que
//! empresas conozca a usuarios: envuelve los comandos de empresas y, después de crear, le pide los roles a usuarios por
//! su API pública ([`AsegurarRolesBase`]).

use empresas_application::{ComandosEmpresas, CrearEmpresa, EditarEmpresa, EmpresaVista, ErrorEmpresas};
use kernel::{Actor, EmpresaId};
use sqlx::PgPool;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use usuarios_api::AsegurarRolesBase;

/// Lo más que puede tardar una vuelta del trabajo: pasado ese tiempo se corta y se deja una traza (nunca más que el
/// intervalo, para que las vueltas no se apilen).
const TOPE_DE_UNA_VUELTA: Duration = Duration::from_secs(30);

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

/// Repite `accion` cada `intervalo` hasta que `apagado` cambie (o su emisor desaparezca). Es una sola tarea, sin trabajo
/// sin límite (ARCH-07): una vuelta a la vez, cada una con tope de tiempo, y se cancela en cuanto llega el apagado, aun a
/// mitad de una vuelta. Una falla o un tiempo agotado quedan en las trazas y la tarea sigue con la próxima vuelta; si la
/// acción creó algo, se cuenta en las trazas.
async fn repetir<F, Fut>(intervalo: Duration, mut apagado: watch::Receiver<bool>, mut accion: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<i32, sqlx::Error>>,
{
    let tope = intervalo.min(TOPE_DE_UNA_VUELTA);
    while !*apagado.borrow() {
        tokio::select! {
            _ = apagado.changed() => break,
            () = tokio::time::sleep(intervalo) => {}
        }
        tokio::select! {
            _ = apagado.changed() => break,
            vuelta = tokio::time::timeout(tope, accion()) => match vuelta {
                Ok(Ok(0)) => {}
                Ok(Ok(creados)) => tracing::info!(creados, "roles base completados en empresas que no los tenían"),
                Ok(Err(e)) => tracing::warn!(error = %e, "no se pudieron completar los roles base; se reintenta"),
                Err(_) => tracing::warn!(?tope, "completar los roles base tardó demasiado; se reintenta"),
            },
        }
    }
}

/// Lanza la tarea que cada `intervalo` completa los roles base de las empresas que no los tengan, con
/// `usuarios_outbound::completar_roles_base` (una función `SECURITY DEFINER` que `crm_app` puede ejecutar y nada más).
/// Recupera la empresa cuyos roles fallaron al crearla ([`ComandosEmpresasConRolesBase`]) sin reiniciar el servicio. Se
/// apaga con el mismo aviso de apagado que el servidor; quien la lanza espera el `JoinHandle`.
pub fn completar_roles_cada(
    pool: PgPool,
    intervalo: Duration,
    apagado: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(repetir(intervalo, apagado, move || {
        let pool = pool.clone();
        async move { usuarios_outbound::completar_roles_base(&pool).await }
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod pruebas {
    use super::*;
    use kernel::{ErrorAlmacen, Version};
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
        let tarea = tokio::spawn(repetir(CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move { Ok(i32::try_from(c.fetch_add(1, Ordering::SeqCst)).unwrap()) }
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
        let tarea = tokio::spawn(repetir(CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move {
                // Las vueltas impares fallan.
                if c.fetch_add(1, Ordering::SeqCst).is_multiple_of(2) {
                    Err(sqlx::Error::PoolTimedOut)
                } else {
                    Ok(0)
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
        let tarea = tokio::spawn(repetir(CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                std::future::pending::<Result<i32, sqlx::Error>>().await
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
        repetir(CORTO, aviso, move || {
            let c = Arc::clone(&c);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(0)
            }
        })
        .await;
        assert_eq!(cuenta.load(Ordering::SeqCst), 0);
    }
}
