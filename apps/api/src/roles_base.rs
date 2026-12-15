//! Crear una empresa deja también sus 5 roles base. Lo orquesta `apps/api` (la raíz de composición) sin eventos y sin que
//! empresas conozca a usuarios: envuelve los comandos de empresas y, después de crear, le pide los roles a usuarios por
//! su API pública ([`AsegurarRolesBase`]).

use empresas_application::{ComandosEmpresas, CrearEmpresa, EditarEmpresa, EmpresaVista, ErrorEmpresas};
use kernel::{Actor, EmpresaId};
use std::sync::Arc;
use usuarios_api::AsegurarRolesBase;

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
    /// almacén; no se reintenta la creación (daría «slug repetido»). Los roles que falten se completan al siguiente
    /// arranque con `usuarios_outbound::completar_roles_base`.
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
}
