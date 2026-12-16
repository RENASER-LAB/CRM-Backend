//! Agregar a una persona a una empresa también le avisa por correo. Lo orquesta `apps/api` (la raíz de composición) sin
//! eventos y sin que usuarios conozca a notificaciones: envuelve los comandos de usuarios y, después de agregar, le pide
//! el aviso a notificaciones por su API pública ([`EncolarAviso`]). Es el mismo patrón que `roles_base`.

use empresas_api::ConsultaEmpresas;
use kernel::{Actor, EmpresaId, RolId, UsuarioId};
use notificaciones_api::{Aviso, EncolarAviso};
use std::sync::Arc;
use usuarios_application::{
    AgregarPersona, CambiarPermisos, CambiarRol, ComandosUsuarios, ErrorUsuarios, MiembroVista,
    PermisosRolVista,
};

/// Los comandos de usuarios, más el aviso al agregar. `agregar` es la única que cambia; las demás pasan tal cual.
pub struct ComandosUsuariosConAviso<C, E, N> {
    comandos: Arc<C>,
    empresas: Arc<E>,
    avisos: Arc<N>,
}

impl<C, E, N> ComandosUsuariosConAviso<C, E, N> {
    pub fn nuevo(comandos: Arc<C>, empresas: Arc<E>, avisos: Arc<N>) -> Self {
        Self {
            comandos,
            empresas,
            avisos,
        }
    }
}

impl<C, E, N> ComandosUsuariosConAviso<C, E, N>
where
    E: ConsultaEmpresas,
    N: EncolarAviso,
{
    /// Encola el aviso de la persona recién agregada: pide el nombre de la empresa con [`ConsultaEmpresas::nombre`] y lo
    /// encola con [`EncolarAviso::encolar`], que es idempotente. Nada de esto cambia la respuesta: si algo falla, la
    /// persona ya quedó agregada, así que solo se deja una traza con los ids (nunca el correo).
    async fn avisar(&self, empresa: EmpresaId, persona: &MiembroVista) {
        let nombre = match self.empresas.nombre(empresa).await {
            Ok(Some(n)) => n,
            Ok(None) => {
                tracing::warn!(empresa = %empresa, "no se avisó a la persona agregada: la empresa ya no existe");
                return;
            }
            Err(e) => {
                tracing::error!(empresa = %empresa, usuario = %persona.usuario_id, error = %e, "no se avisó a la persona agregada: no se pudo leer la empresa");
                return;
            }
        };
        let aviso = Aviso::PersonaAgregadaAEmpresa {
            empresa,
            empresa_nombre: nombre,
            usuario: persona.usuario_id,
            correo: persona.correo.clone(),
            nombre: persona.nombre.clone(),
            rol: persona.rol.nombre.clone(),
        };
        if let Err(e) = self.avisos.encolar(aviso).await {
            tracing::error!(empresa = %empresa, usuario = %persona.usuario_id, error = %e, "la persona se agregó pero su aviso por correo no se pudo encolar");
        }
    }
}

impl<C, E, N> ComandosUsuarios for ComandosUsuariosConAviso<C, E, N>
where
    C: ComandosUsuarios,
    E: ConsultaEmpresas,
    N: EncolarAviso,
{
    /// Agrega a la persona con los comandos de usuarios y, solo si salió bien, le avisa con [`Self::avisar`]. Si agregar
    /// falla (sin permiso, ya es miembro, empresa suspendida…), no se avisa nada.
    async fn agregar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: AgregarPersona,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        let persona = self.comandos.agregar(actor, empresa, datos).await?;
        self.avisar(empresa, &persona).await;
        Ok(persona)
    }

    /// Pasa a [`ComandosUsuarios::cambiar_rol`] sin cambios.
    async fn cambiar_rol(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        datos: CambiarRol,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.comandos.cambiar_rol(actor, empresa, usuario, datos).await
    }

    /// Pasa a [`ComandosUsuarios::suspender`] sin cambios.
    async fn suspender(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.comandos.suspender(actor, empresa, usuario).await
    }

    /// Pasa a [`ComandosUsuarios::activar`] sin cambios.
    async fn activar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MiembroVista, ErrorUsuarios> {
        self.comandos.activar(actor, empresa, usuario).await
    }

    /// Pasa a [`ComandosUsuarios::cambiar_permisos`] sin cambios: cambiar los permisos de un rol no avisa a nadie.
    async fn cambiar_permisos(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        rol: RolId,
        datos: CambiarPermisos,
    ) -> Result<PermisosRolVista, ErrorUsuarios> {
        self.comandos.cambiar_permisos(actor, empresa, rol, datos).await
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use empresas_api::EstadoEmpresaPublico;
    use kernel::{ErrorAlmacen, RolId, Version};
    use notificaciones_api::{Encolado, ErrorEncolar};
    use std::sync::Mutex;
    use time::OffsetDateTime;
    use usuarios_application::RolVista;
    use uuid::Uuid;

    fn persona() -> MiembroVista {
        MiembroVista {
            usuario_id: UsuarioId::desde(Uuid::from_u128(5)),
            correo: "rosa@renaser.pe".into(),
            nombre: "Rosa Quispe".into(),
            rol: RolVista {
                id: RolId::desde(Uuid::from_u128(6)),
                nombre: "Marketing".into(),
                es_sistema: true,
            },
            estado: "activa",
            version: Version(1),
            creado_en: OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn empresa() -> EmpresaId {
        EmpresaId::desde(Uuid::from_u128(9))
    }

    fn admin() -> Actor {
        Actor {
            usuario: None,
            admin_plataforma: true,
            membresias: vec![],
        }
    }

    fn datos() -> AgregarPersona {
        AgregarPersona {
            correo: "rosa@renaser.pe".into(),
            nombre: "Rosa Quispe".into(),
            rol_id: RolId::desde(Uuid::from_u128(6)),
        }
    }

    /// Comandos de usuarios de mentira: `agregar` da la persona o el error que se le programó; los demás cuentan que se
    /// los llamó.
    struct Falsos {
        agregar: Result<MiembroVista, ErrorUsuarios>,
        otros: Mutex<usize>,
    }

    impl Falsos {
        fn que_agrega() -> Arc<Self> {
            Arc::new(Self {
                agregar: Ok(persona()),
                otros: Mutex::new(0),
            })
        }
        fn que_falla(e: ErrorUsuarios) -> Arc<Self> {
            Arc::new(Self {
                agregar: Err(e),
                otros: Mutex::new(0),
            })
        }
        fn otro(&self) -> Result<MiembroVista, ErrorUsuarios> {
            *self.otros.lock().unwrap() += 1;
            Ok(persona())
        }
    }

    impl ComandosUsuarios for Falsos {
        async fn agregar(
            &self,
            _: &Actor,
            _: EmpresaId,
            _: AgregarPersona,
        ) -> Result<MiembroVista, ErrorUsuarios> {
            self.agregar.clone()
        }
        async fn cambiar_rol(
            &self,
            _: &Actor,
            _: EmpresaId,
            _: UsuarioId,
            _: CambiarRol,
        ) -> Result<MiembroVista, ErrorUsuarios> {
            self.otro()
        }
        async fn suspender(
            &self,
            _: &Actor,
            _: EmpresaId,
            _: UsuarioId,
        ) -> Result<MiembroVista, ErrorUsuarios> {
            self.otro()
        }
        async fn activar(
            &self,
            _: &Actor,
            _: EmpresaId,
            _: UsuarioId,
        ) -> Result<MiembroVista, ErrorUsuarios> {
            self.otro()
        }
        async fn cambiar_permisos(
            &self,
            _: &Actor,
            _: EmpresaId,
            _: RolId,
            _: CambiarPermisos,
        ) -> Result<PermisosRolVista, ErrorUsuarios> {
            *self.otros.lock().unwrap() += 1;
            Err(ErrorUsuarios::RolProtegido)
        }
    }

    /// La API de empresas de mentira: da un nombre, dice que no existe o falla.
    struct Empresas(Result<Option<String>, ErrorAlmacen>);

    impl ConsultaEmpresas for Empresas {
        async fn estado(&self, _: EmpresaId) -> Result<Option<EstadoEmpresaPublico>, ErrorAlmacen> {
            Ok(Some(EstadoEmpresaPublico::Activa))
        }
        async fn ids(&self, _: Option<EmpresaId>, _: kernel::Limite) -> Result<Vec<EmpresaId>, ErrorAlmacen> {
            Ok(vec![])
        }
        async fn nombre(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            self.0.clone()
        }
        async fn zona_horaria(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(Some("America/Lima".into()))
        }
    }

    /// Notificaciones de mentira: anota cada aviso y falla si se le dice.
    #[derive(Default)]
    struct Avisos {
        vistos: Mutex<Vec<Aviso>>,
        falla: bool,
    }

    impl EncolarAviso for Avisos {
        async fn encolar(&self, aviso: Aviso) -> Result<Encolado, ErrorEncolar> {
            self.vistos.lock().unwrap().push(aviso);
            if self.falla {
                Err(ErrorEncolar::Almacen(ErrorAlmacen::NoDisponible))
            } else {
                Ok(Encolado::Nuevo)
            }
        }
    }

    fn con(
        comandos: &Arc<Falsos>,
        nombre: Result<Option<String>, ErrorAlmacen>,
        avisos: &Arc<Avisos>,
    ) -> ComandosUsuariosConAviso<Falsos, Empresas, Avisos> {
        ComandosUsuariosConAviso::nuevo(
            Arc::clone(comandos),
            Arc::new(Empresas(nombre)),
            Arc::clone(avisos),
        )
    }

    // Aceptación: 010-R13
    #[tokio::test]
    async fn al_agregar_a_la_persona_se_encola_su_aviso_con_los_datos_del_hecho() {
        let (c, a) = (Falsos::que_agrega(), Arc::new(Avisos::default()));
        let r = con(&c, Ok(Some("Escuela Renaser".into())), &a)
            .agregar(&admin(), empresa(), datos())
            .await;
        assert_eq!(r.unwrap(), persona());
        assert_eq!(
            *a.vistos.lock().unwrap(),
            vec![Aviso::PersonaAgregadaAEmpresa {
                empresa: empresa(),
                empresa_nombre: "Escuela Renaser".into(),
                usuario: UsuarioId::desde(Uuid::from_u128(5)),
                correo: "rosa@renaser.pe".into(),
                nombre: "Rosa Quispe".into(),
                rol: "Marketing".into(),
            }]
        );
    }

    #[tokio::test]
    async fn si_agregar_falla_no_se_avisa_nada() {
        for error in [
            ErrorUsuarios::SinPermiso,
            ErrorUsuarios::YaEsMiembro,
            ErrorUsuarios::EmpresaSuspendida,
        ] {
            let (c, a) = (Falsos::que_falla(error.clone()), Arc::new(Avisos::default()));
            let r = con(&c, Ok(Some("X".into())), &a)
                .agregar(&admin(), empresa(), datos())
                .await;
            assert_eq!(r, Err(error));
            assert!(a.vistos.lock().unwrap().is_empty());
        }
    }

    // Aceptación: 010-R13
    #[tokio::test]
    async fn si_el_aviso_no_se_puede_encolar_la_persona_igual_queda_agregada() {
        let (c, a) = (
            Falsos::que_agrega(),
            Arc::new(Avisos {
                falla: true,
                ..Avisos::default()
            }),
        );
        let r = con(&c, Ok(Some("X".into())), &a)
            .agregar(&admin(), empresa(), datos())
            .await;
        assert_eq!(r.unwrap(), persona(), "la respuesta no cambia");
        assert_eq!(a.vistos.lock().unwrap().len(), 1, "se intentó encolar");
    }

    #[tokio::test]
    async fn si_no_se_puede_leer_la_empresa_la_persona_igual_queda_agregada_sin_aviso() {
        for nombre in [Ok(None), Err(ErrorAlmacen::NoDisponible)] {
            let (c, a) = (Falsos::que_agrega(), Arc::new(Avisos::default()));
            let r = con(&c, nombre, &a).agregar(&admin(), empresa(), datos()).await;
            assert_eq!(r.unwrap(), persona());
            assert!(a.vistos.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn los_demas_comandos_pasan_sin_avisar() {
        let (c, a) = (Falsos::que_agrega(), Arc::new(Avisos::default()));
        let d = con(&c, Ok(Some("X".into())), &a);
        let u = UsuarioId::desde(Uuid::from_u128(5));
        d.suspender(&admin(), empresa(), u).await.unwrap();
        d.activar(&admin(), empresa(), u).await.unwrap();
        d.cambiar_rol(
            &admin(),
            empresa(),
            u,
            CambiarRol {
                version: Version(1),
                rol_id: RolId::desde(Uuid::nil()),
            },
        )
        .await
        .unwrap();
        let protegido = d
            .cambiar_permisos(
                &admin(),
                empresa(),
                RolId::desde(Uuid::nil()),
                CambiarPermisos {
                    version: Version(1),
                    permisos: vec![],
                },
            )
            .await;
        assert!(
            matches!(protegido, Err(ErrorUsuarios::RolProtegido)),
            "el error pasa tal cual"
        );
        assert_eq!(*c.otros.lock().unwrap(), 4);
        assert!(a.vistos.lock().unwrap().is_empty());
    }
}
