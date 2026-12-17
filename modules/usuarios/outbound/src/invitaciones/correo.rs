//! El correo de la invitación, por el módulo de notificaciones y su API pública (`notificaciones-api`), nunca por su cola ni sus
//! tablas (ARCH-04). Arma el enlace con el token y el nombre de la empresa, y encola el aviso: encolar no espera al servidor de
//! correo y es idempotente por invitación y número de envío.

use empresas_api::ConsultaEmpresas;
use notificaciones_api::{Aviso, EncolarAviso};
use std::sync::Arc;
use usuarios_application::ports::outbound::{DatosDelCorreo, EnviarInvitacion, ErrorCorreoInvitacion};

/// La ruta del frontend que acepta la invitación. Decisión por confirmar con el dueño y el frontend (spec 013, pieza B).
const RUTA_ACEPTAR: &str = "/aceptar-invitacion";

/// [`EnviarInvitacion`] sobre [`EncolarAviso`] y [`ConsultaEmpresas`]; `apps/api` les pasa los servicios de cada módulo.
pub struct InvitacionesPorCorreo<N, E> {
    avisos: Arc<N>,
    empresas: Arc<E>,
    /// La dirección del frontend, sin barra final (por ejemplo `http://localhost:3000`).
    url_app: String,
}

impl<N, E> InvitacionesPorCorreo<N, E> {
    /// Arma el adaptador con la cola de avisos y la consulta a empresas (las API públicas de otros módulos) y la dirección del
    /// frontend, a la que le quita la barra final. Lo compone `apps/api` como el [`EnviarInvitacion`] de los casos de uso.
    pub fn nuevo(avisos: Arc<N>, empresas: Arc<E>, url_app: &str) -> Self {
        Self {
            avisos,
            empresas,
            url_app: url_app.trim_end_matches('/').to_owned(),
        }
    }

    /// El enlace que la persona abre: la ruta del frontend con el token en el FRAGMENTO (`#token=…`), no en la query: el
    /// navegador no manda el fragmento al servidor, así que el token no sale en el `Referer` ni en los registros de un proxy. El
    /// token es hexadecimal, no necesita escape.
    fn enlace(&self, token: &str) -> String {
        format!("{}{RUTA_ACEPTAR}#token={token}", self.url_app)
    }
}

impl<N: EncolarAviso, E: ConsultaEmpresas> EnviarInvitacion for InvitacionesPorCorreo<N, E> {
    /// Pide el nombre de la empresa con [`ConsultaEmpresas::nombre`] y encola el aviso con [`EncolarAviso::encolar`]. Cualquier
    /// falla (la empresa ya no existe, la cola no responde, un dato inválido) es un [`ErrorCorreoInvitacion`] y queda en las
    /// trazas con los ids, nunca con el correo ni el token.
    async fn enviar(&self, d: &DatosDelCorreo<'_>) -> Result<(), ErrorCorreoInvitacion> {
        let falla = |motivo: &str, detalle: String| {
            tracing::error!(empresa = %d.empresa, invitacion = %d.invitacion, motivo, detalle, "no se pudo encolar el correo de la invitación");
            ErrorCorreoInvitacion
        };
        let empresa_nombre = match self.empresas.nombre(d.empresa).await {
            Ok(Some(n)) => n,
            Ok(None) => return Err(falla("la empresa no existe", String::new())),
            Err(e) => return Err(falla("no se pudo leer la empresa", e.to_string())),
        };
        let aviso = Aviso::InvitacionAEmpresa {
            empresa: d.empresa,
            empresa_nombre,
            invitacion: d.invitacion.to_string(),
            envio: u32::try_from(d.envios).unwrap_or(1),
            correo: d.correo.to_owned(),
            nombre: d.nombre.to_owned(),
            rol: d.rol.to_owned(),
            enlace: self.enlace(d.token),
            vence_en: d.expira_en,
        };
        self.avisos
            .encolar(aviso)
            .await
            .map(|_| ())
            .map_err(|e| falla("no se pudo encolar", e.to_string()))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use kernel::{EmpresaId, ErrorAlmacen, Limite};
    use notificaciones_api::{Encolado, ErrorEncolar};
    use std::sync::Mutex;
    use time::OffsetDateTime;
    use usuarios_domain::InvitacionId;
    use uuid::Uuid;

    #[derive(Default)]
    struct Cola(Mutex<Vec<Aviso>>);
    impl EncolarAviso for Cola {
        async fn encolar(&self, aviso: Aviso) -> Result<Encolado, ErrorEncolar> {
            self.0.lock().unwrap().push(aviso);
            Ok(Encolado::Nuevo)
        }
    }

    struct Empresas(Option<&'static str>);
    impl ConsultaEmpresas for Empresas {
        async fn estado(
            &self,
            _: EmpresaId,
        ) -> Result<Option<empresas_api::EstadoEmpresaPublico>, ErrorAlmacen> {
            Ok(None)
        }
        async fn ids(&self, _: Option<EmpresaId>, _: Limite) -> Result<Vec<EmpresaId>, ErrorAlmacen> {
            Ok(vec![])
        }
        async fn nombre(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(self.0.map(str::to_owned))
        }
        async fn zona_horaria(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(None)
        }
    }

    fn datos<'a>(token: &'a str) -> DatosDelCorreo<'a> {
        DatosDelCorreo {
            empresa: EmpresaId::desde(Uuid::from_u128(1)),
            invitacion: InvitacionId::desde(Uuid::from_u128(2)),
            envios: 2,
            correo: "rosa@renaser.pe",
            nombre: "Rosa Quispe",
            rol: "Marketing",
            token,
            expira_en: OffsetDateTime::UNIX_EPOCH,
        }
    }

    // Aceptación: 013-R5
    // Seguridad: el token del enlace va en el fragmento (`#token=`) y no en la query, para que no salga en el `Referer` ni en
    // los registros de un proxy.
    #[tokio::test]
    async fn encola_el_aviso_con_el_enlace_del_frontend_y_el_nombre_de_la_empresa() {
        let cola = Arc::new(Cola::default());
        let c = InvitacionesPorCorreo::nuevo(
            Arc::clone(&cola),
            Arc::new(Empresas(Some("Renaser"))),
            "http://localhost:3000/",
        );
        c.enviar(&datos("abc")).await.unwrap();
        let avisos = cola.0.lock().unwrap();
        let Aviso::InvitacionAEmpresa {
            empresa_nombre,
            envio,
            enlace,
            correo,
            ..
        } = &avisos[0]
        else {
            panic!("{:?}", avisos[0])
        };
        assert_eq!(empresa_nombre, "Renaser");
        assert_eq!(*envio, 2);
        assert_eq!(enlace, "http://localhost:3000/aceptar-invitacion#token=abc");
        assert!(!enlace.contains('?'), "el token no va en la query");
        assert_eq!(correo, "rosa@renaser.pe");
    }

    #[tokio::test]
    async fn si_la_empresa_no_existe_no_se_encola_nada() {
        let cola = Arc::new(Cola::default());
        let c = InvitacionesPorCorreo::nuevo(
            Arc::clone(&cola),
            Arc::new(Empresas(None)),
            "http://localhost:3000",
        );
        assert_eq!(c.enviar(&datos("abc")).await, Err(ErrorCorreoInvitacion));
        assert!(cola.0.lock().unwrap().is_empty());
    }
}
