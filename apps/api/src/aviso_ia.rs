//! Cuando el agente de publicaciones se detiene (se acabó el cupo de ChatGPT o venció su sesión) se avisa por correo a
//! Coordinación de marketing de esa empresa (spec 022). Lo orquesta `apps/api` con el patrón de [`crate::avisos`]:
//! publicaciones solo conoce el puerto [`AvisarCoordinacion`]; aquí se pide el nombre de la empresa por su API pública
//! ([`ConsultaEmpresas`]), las personas con el rol por la de usuarios ([`ConsultaPersonas`]) y cada correo se encola por la
//! de notificaciones ([`EncolarAviso`]).

use empresas_api::ConsultaEmpresas;
use kernel::{EmpresaId, ErrorAlmacen};
use notificaciones_api::{Aviso, EncolarAviso, ErrorEncolar, MotivoIaSinCupo};
use publicaciones_application::ports::outbound::{AvisarCoordinacion, MotivoAviso, Reloj};
use usuarios_api::ConsultaPersonas;

/// El rol al que se le avisa: el que decide qué hacer cuando la IA se detiene.
const ROL_COORDINACION: &str = "Coordinación de marketing";

/// Cuánto dura un corte para el aviso (decisión del dueño, 2026-12-16): un correo por empresa y por ventana de 6 horas,
/// aunque varias publicaciones se detengan o se reintenten; si el corte sigue, la ventana siguiente manda un recordatorio.
const VENTANA_DEL_CORTE: i64 = 6 * 60 * 60;

/// El inicio de la ventana de [`VENTANA_DEL_CORTE`] en la que cae `ahora` (en UTC). Es el `desde` del aviso: la clave de
/// notificaciones lo lleva, así que dentro de la misma ventana el aviso no se repite. Lo usa [`AvisoACoordinacion`].
fn inicio_del_corte(ahora: time::OffsetDateTime) -> time::OffsetDateTime {
    let segundos = ahora.unix_timestamp();
    let inicio = segundos - segundos.rem_euclid(VENTANA_DEL_CORTE);
    // Inalcanzable: `inicio` nunca es mayor que `ahora`, que ya es una fecha válida. Si fallara, se usa la hora exacta.
    time::OffsetDateTime::from_unix_timestamp(inicio).unwrap_or(ahora)
}

/// Avisa por correo a las personas activas de Coordinación de marketing de la empresa. El `desde` del aviso es el inicio
/// de su ventana ([`inicio_del_corte`]), así que el mismo corte no se manda dos veces y uno nuevo sí.
pub struct AvisoACoordinacion<E, U, N, R> {
    empresas: E,
    personas: U,
    avisos: N,
    reloj: R,
}

impl<E, U, N, R> AvisoACoordinacion<E, U, N, R> {
    /// Junta las API de empresas, usuarios y notificaciones con el reloj. Lo arma `crate::agente` al encender el agente.
    pub fn nuevo(empresas: E, personas: U, avisos: N, reloj: R) -> Self {
        Self {
            empresas,
            personas,
            avisos,
            reloj,
        }
    }
}

/// El motivo de publicaciones, traducido al de notificaciones, y desde cuándo vuelve el cupo (solo el cupo lo sabe).
fn motivo_y_regreso(motivo: MotivoAviso) -> (MotivoIaSinCupo, Option<time::OffsetDateTime>) {
    match motivo {
        MotivoAviso::SinCupo { vuelve_en } => (MotivoIaSinCupo::SinCupo, vuelve_en),
        MotivoAviso::SesionVencida => (MotivoIaSinCupo::SesionVencida, None),
    }
}

/// Qué falló al encolar, sin el texto del error: puede traer datos de la persona (el correo), y a las trazas solo van ids.
fn causa(e: &ErrorEncolar) -> &'static str {
    match e {
        ErrorEncolar::Invalido(_) => "el aviso no es válido",
        ErrorEncolar::Almacen(_) => "la cola no respondió",
    }
}

impl<E, U, N, R> AvisoACoordinacion<E, U, N, R>
where
    E: ConsultaEmpresas,
    U: ConsultaPersonas,
{
    /// Las personas a avisar y el nombre de la empresa, o `None` (con su traza) si falta algo: sin empresa, sin lectura o
    /// sin nadie en Coordinación no hay a quién escribir. Usa [`ConsultaEmpresas::nombre`] y
    /// [`ConsultaPersonas::miembros_con_rol`].
    async fn destinatarios(&self, empresa: EmpresaId) -> Option<(String, Vec<usuarios_api::Destinatario>)> {
        let nombre = match self.empresas.nombre(empresa).await {
            Ok(Some(n)) => n,
            Ok(None) => {
                tracing::warn!(empresa = %empresa, "no se avisó a Coordinación: la empresa ya no existe");
                return None;
            }
            Err(e) => {
                tracing::error!(empresa = %empresa, error = %e, "no se avisó a Coordinación: no se pudo leer la empresa");
                return None;
            }
        };
        match self.personas.miembros_con_rol(empresa, ROL_COORDINACION).await {
            Ok(p) if p.is_empty() => {
                tracing::warn!(empresa = %empresa, "no se avisó a Coordinación: la empresa no tiene a nadie con ese rol");
                None
            }
            Ok(p) => Some((nombre, p)),
            Err(e) => {
                tracing::error!(empresa = %empresa, error = %e, "no se avisó a Coordinación: no se pudo leer a sus personas");
                None
            }
        }
    }
}

impl<E, U, N, R> AvisarCoordinacion for AvisoACoordinacion<E, U, N, R>
where
    E: ConsultaEmpresas,
    U: ConsultaPersonas,
    N: EncolarAviso,
    R: Reloj,
{
    /// Encola un [`Aviso::IaSinCupo`] por cada persona activa de Coordinación (ver [`Self::destinatarios`]), con
    /// [`EncolarAviso::encolar`], que es idempotente por persona y corte. Nunca devuelve error: si algo falla (sin
    /// Coordinación, base o cola caída) el trabajo sigue su camino y solo queda una traza con los ids de empresa y
    /// usuario, sin correos ni nombres. Un fallo con una persona no impide avisar a las demás. Lo llama `Procesador`.
    async fn avisar(&self, empresa: EmpresaId, motivo: MotivoAviso) -> Result<(), ErrorAlmacen> {
        let Some((empresa_nombre, personas)) = self.destinatarios(empresa).await else {
            return Ok(());
        };
        let desde = inicio_del_corte(self.reloj.ahora());
        let (motivo_ia, vuelve_en) = motivo_y_regreso(motivo);
        for p in personas {
            let usuario = p.usuario;
            let aviso = Aviso::IaSinCupo {
                empresa,
                empresa_nombre: empresa_nombre.clone(),
                usuario,
                correo: p.correo,
                nombre: p.nombre,
                motivo: motivo_ia,
                desde,
                vuelve_en,
            };
            if let Err(e) = self.avisos.encolar(aviso).await {
                tracing::error!(empresa = %empresa, usuario = %usuario, ?motivo_ia, causa = causa(&e), "no se encoló el aviso de la IA detenida a esta persona de Coordinación");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use kernel::{EmpresaId, Limite, MarcasVisibles, Membresia, Permiso, UsuarioId};
    use notificaciones_api::Encolado;
    use std::sync::{Arc, Mutex};
    use time::OffsetDateTime;
    use usuarios_api::{Destinatario, PersonaConPermiso};
    use uuid::Uuid;

    /// El inicio de una ventana de 6 horas (1_799_992_800 es múltiplo de 21_600).
    const DESDE: i64 = 1_799_992_800;

    fn empresa() -> EmpresaId {
        EmpresaId::desde(Uuid::from_u128(9))
    }

    fn en(segundos: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(segundos).unwrap()
    }

    fn persona(n: u128) -> Destinatario {
        Destinatario {
            usuario: UsuarioId::desde(Uuid::from_u128(n)),
            correo: format!("coord{n}@renaser.pe"),
            nombre: format!("Coordinadora {n}"),
        }
    }

    /// Empresas de mentira: da el nombre (o el error) que se le programó.
    struct Empresas(Result<Option<String>, ErrorAlmacen>);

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
            self.0.clone()
        }
        async fn zona_horaria(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(Some("America/Lima".into()))
        }
    }

    /// Usuarios de mentira: anota por qué rol se pidió y da las personas (o el error) programados.
    struct Personas {
        da: Result<Vec<Destinatario>, ErrorAlmacen>,
        roles: Mutex<Vec<String>>,
    }

    impl Personas {
        fn con(da: Result<Vec<Destinatario>, ErrorAlmacen>) -> Self {
            Self {
                da,
                roles: Mutex::default(),
            }
        }
    }

    impl ConsultaPersonas for Personas {
        async fn por_correo(&self, _: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
            Ok(None)
        }
        async fn membresias(&self, _: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
            Ok(vec![])
        }
        async fn con_permiso(
            &self,
            _: EmpresaId,
            _: Permiso,
        ) -> Result<Vec<PersonaConPermiso>, ErrorAlmacen> {
            Ok(vec![])
        }
        async fn miembros_con_rol(&self, _: EmpresaId, rol: &str) -> Result<Vec<Destinatario>, ErrorAlmacen> {
            self.roles.lock().unwrap().push(rol.to_owned());
            self.da.clone()
        }
        async fn marcas_visibles(&self, _: EmpresaId, _: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
            Ok(MarcasVisibles::Todas)
        }
    }

    /// Notificaciones de mentira: anota cada aviso y falla con `falla` si se le dio uno (el texto trae un correo, para ver
    /// que las trazas no lo repiten).
    #[derive(Default)]
    struct Cola {
        vistos: Mutex<Vec<Aviso>>,
        falla: Option<ErrorEncolar>,
    }

    impl EncolarAviso for Cola {
        async fn encolar(&self, aviso: Aviso) -> Result<Encolado, ErrorEncolar> {
            self.vistos.lock().unwrap().push(aviso);
            self.falla.clone().map_or(Ok(Encolado::Nuevo), Err)
        }
    }

    struct RelojFijo;

    impl Reloj for RelojFijo {
        fn ahora(&self) -> OffsetDateTime {
            en(DESDE + 1234)
        }
    }

    type Adaptador<'a> = AvisoACoordinacion<Empresas, &'a Personas, &'a Cola, RelojFijo>;

    impl ConsultaPersonas for &Personas {
        async fn por_correo(&self, c: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
            (**self).por_correo(c).await
        }
        async fn membresias(&self, u: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
            (**self).membresias(u).await
        }
        async fn con_permiso(
            &self,
            e: EmpresaId,
            p: Permiso,
        ) -> Result<Vec<PersonaConPermiso>, ErrorAlmacen> {
            (**self).con_permiso(e, p).await
        }
        async fn miembros_con_rol(&self, e: EmpresaId, r: &str) -> Result<Vec<Destinatario>, ErrorAlmacen> {
            (**self).miembros_con_rol(e, r).await
        }
        async fn marcas_visibles(&self, e: EmpresaId, u: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
            (**self).marcas_visibles(e, u).await
        }
    }

    impl EncolarAviso for &Cola {
        async fn encolar(&self, aviso: Aviso) -> Result<Encolado, ErrorEncolar> {
            (**self).encolar(aviso).await
        }
    }

    fn con<'a>(nombre: Result<Option<String>, ErrorAlmacen>, p: &'a Personas, c: &'a Cola) -> Adaptador<'a> {
        AvisoACoordinacion::nuevo(Empresas(nombre), p, c, RelojFijo)
    }

    fn escuela() -> Result<Option<String>, ErrorAlmacen> {
        Ok(Some("Escuela Renaser".into()))
    }

    /// Un aviso como el que debe encolarse para la persona `n`.
    fn esperado(n: u128, motivo: MotivoIaSinCupo, vuelve_en: Option<OffsetDateTime>) -> Aviso {
        let p = persona(n);
        Aviso::IaSinCupo {
            empresa: empresa(),
            empresa_nombre: "Escuela Renaser".into(),
            usuario: p.usuario,
            correo: p.correo,
            nombre: p.nombre,
            motivo,
            desde: en(DESDE),
            vuelve_en,
        }
    }

    /// Escritor que junta lo que escribe `tracing`, para revisar qué queda en las trazas.
    #[derive(Clone, Default)]
    struct Trazas(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Trazas {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Trazas {
        /// Fija este escritor como destino de las trazas de este hilo mientras viva la guardia que devuelve.
        fn capturar(&self) -> tracing::subscriber::DefaultGuard {
            let escritor = self.clone();
            tracing::subscriber::set_default(
                tracing_subscriber::fmt()
                    .with_writer(move || escritor.clone())
                    .with_ansi(false)
                    .finish(),
            )
        }
        fn texto(&self) -> String {
            String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
        }
    }

    // Aceptación: 022-R1
    #[tokio::test]
    async fn sin_cupo_encola_un_aviso_por_cada_persona_de_coordinacion_con_motivo_desde_y_regreso() {
        let (p, c) = (Personas::con(Ok(vec![persona(1), persona(2)])), Cola::default());
        let vuelve = en(DESDE + 3600);
        con(escuela(), &p, &c)
            .avisar(
                empresa(),
                MotivoAviso::SinCupo {
                    vuelve_en: Some(vuelve),
                },
            )
            .await
            .unwrap();
        assert_eq!(
            *c.vistos.lock().unwrap(),
            vec![
                esperado(1, MotivoIaSinCupo::SinCupo, Some(vuelve)),
                esperado(2, MotivoIaSinCupo::SinCupo, Some(vuelve)),
            ]
        );
        assert_eq!(
            *p.roles.lock().unwrap(),
            ["Coordinación de marketing"],
            "pide solo ese rol"
        );
    }

    // Aceptación: 022-R1
    #[tokio::test]
    async fn sin_cupo_y_sin_hora_de_regreso_va_sin_hora_y_la_sesion_vencida_nunca_la_lleva() {
        let (p, c) = (Personas::con(Ok(vec![persona(1)])), Cola::default());
        let a = con(escuela(), &p, &c);
        a.avisar(empresa(), MotivoAviso::SinCupo { vuelve_en: None })
            .await
            .unwrap();
        a.avisar(empresa(), MotivoAviso::SesionVencida).await.unwrap();
        assert_eq!(
            *c.vistos.lock().unwrap(),
            vec![
                esperado(1, MotivoIaSinCupo::SinCupo, None),
                esperado(1, MotivoIaSinCupo::SesionVencida, None),
            ]
        );
    }

    // Aceptación: 022-R3
    #[tokio::test]
    async fn sin_nadie_en_coordinacion_no_se_encola_nada_y_solo_queda_una_traza_con_la_empresa() {
        let trazas = Trazas::default();
        let _g = trazas.capturar();
        let (p, c) = (Personas::con(Ok(vec![])), Cola::default());
        let r = con(escuela(), &p, &c)
            .avisar(empresa(), MotivoAviso::SesionVencida)
            .await;
        assert_eq!(r, Ok(()));
        assert!(c.vistos.lock().unwrap().is_empty());
        let t = trazas.texto();
        assert!(
            t.contains("nadie con ese rol") && t.contains(&empresa().to_string()),
            "{t}"
        );
    }

    // Aceptación: 022-R3
    #[tokio::test]
    async fn si_no_se_lee_la_empresa_o_sus_personas_no_se_encola_nada_y_el_trabajo_sigue() {
        let casos = [
            (Ok(None), Ok(vec![persona(1)])),
            (Err(ErrorAlmacen::NoDisponible), Ok(vec![persona(1)])),
            (escuela(), Err(ErrorAlmacen::NoDisponible)),
            (escuela(), Err(ErrorAlmacen::Interno("falló".into()))),
        ];
        for (nombre, personas) in casos {
            let (p, c) = (Personas::con(personas), Cola::default());
            let r = con(nombre, &p, &c)
                .avisar(empresa(), MotivoAviso::SinCupo { vuelve_en: None })
                .await;
            assert_eq!(r, Ok(()), "avisar nunca propaga el error");
            assert!(c.vistos.lock().unwrap().is_empty());
        }
    }

    // Aceptación: 022-R3
    // Seguridad: las trazas del fallo llevan ids y la causa, nunca el correo ni el nombre de la persona.
    #[tokio::test]
    async fn si_la_cola_falla_no_se_propaga_se_avisa_a_las_demas_y_la_traza_no_trae_datos_personales() {
        let trazas = Trazas::default();
        let _g = trazas.capturar();
        let (p, c) = (
            Personas::con(Ok(vec![persona(1), persona(2)])),
            Cola {
                falla: Some(ErrorEncolar::Invalido("correo coord1@renaser.pe no sirve".into())),
                ..Cola::default()
            },
        );
        let r = con(escuela(), &p, &c)
            .avisar(empresa(), MotivoAviso::SinCupo { vuelve_en: None })
            .await;
        assert_eq!(r, Ok(()));
        assert_eq!(
            c.vistos.lock().unwrap().len(),
            2,
            "un fallo no deja sin aviso a la otra persona"
        );
        let t = trazas.texto();
        assert!(
            t.contains(&empresa().to_string()) && t.contains(&persona(1).usuario.to_string()),
            "{t}"
        );
        for dato in ["renaser.pe", "Coordinadora", "Escuela Renaser"] {
            assert!(!t.contains(dato), "la traza trae «{dato}»: {t}");
        }
    }

    // Seguridad: una falla de la cola (no disponible) tampoco filtra datos.
    #[tokio::test]
    async fn con_la_cola_caida_la_traza_dice_la_causa_sin_datos_personales() {
        let trazas = Trazas::default();
        let _g = trazas.capturar();
        let (p, c) = (
            Personas::con(Ok(vec![persona(1)])),
            Cola {
                falla: Some(ErrorEncolar::Almacen(ErrorAlmacen::NoDisponible)),
                ..Cola::default()
            },
        );
        con(escuela(), &p, &c)
            .avisar(empresa(), MotivoAviso::SesionVencida)
            .await
            .unwrap();
        let t = trazas.texto();
        assert!(
            t.contains("la cola no respondió") && !t.contains("renaser.pe"),
            "{t}"
        );
    }

    // Aceptación: 022-R2
    #[test]
    fn dentro_de_la_misma_ventana_el_desde_no_cambia_y_en_la_siguiente_si() {
        let inicio = en(DESDE);
        assert_eq!(inicio_del_corte(en(DESDE)), inicio);
        assert_eq!(inicio_del_corte(en(DESDE + 3600)), inicio);
        assert_eq!(inicio_del_corte(en(DESDE + VENTANA_DEL_CORTE - 1)), inicio);
        assert_eq!(
            inicio_del_corte(en(DESDE + VENTANA_DEL_CORTE)),
            en(DESDE + VENTANA_DEL_CORTE)
        );
    }
}
