//! El trabajador de la cola de salida (spec 024, T6 parte a; R39): toma las filas vencidas de los tipos que sabe procesar, llama
//! a su [`ProcesadorDeSalida`] y las cierra, las reintenta con espera creciente o, al tope de intentos, las cierra con error y sin
//! datos personales. También purga lo enviado hace más de 90 días. Una vuelta es [`TrabajadorDeSalida::una_vuelta`]; el bucle
//! supervisado y el apagado los pone `apps/api` (ARCH-07).

use kernel::ErrorAlmacen;
use std::future::Future;
use time::{Duration, OffsetDateTime};

use webhooks_api::{FinDeSalida, ProcesadorDeSalida, SalidaTomada, TipoSalida};

/// La cola vista por el trabajador (todas las empresas, con `app.trabajador = 'webhooks'`).
pub trait ColaDelTrabajador: Send + Sync {
    /// Toma hasta `limite` filas sin cerrar, de esos tipos, cuyo próximo intento ya pasó (`FOR UPDATE SKIP LOCKED`), y las
    /// arrienda: suben `intentos` y su próximo intento pasa a `ahora + arriendo` (si el trabajador se cae, otro las retoma).
    fn tomar(
        &self,
        tipos: &[TipoSalida],
        limite: i64,
        ahora: OffsetDateTime,
        arriendo: Duration,
    ) -> impl Future<Output = Result<Vec<SalidaTomada>, ErrorAlmacen>> + Send;

    /// Cierra la fila como enviada con su contenido sin datos.
    fn hecho(
        &self,
        fila: &SalidaTomada,
        contenido: &str,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Cierra la fila con un motivo, sin más reintentos y con su contenido sin datos.
    fn imposible(
        &self,
        fila: &SalidaTomada,
        motivo: &'static str,
        contenido: &str,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Deja el próximo intento para `cuando` (el motivo queda en `error` solo al cerrar).
    fn reintentar(
        &self,
        fila: &SalidaTomada,
        cuando: OffsetDateTime,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;

    /// Borra lo enviado antes de `antes`; devuelve cuántas.
    fn purgar(&self, antes: OffsetDateTime) -> impl Future<Output = Result<u64, ErrorAlmacen>> + Send;
}

/// Los números del trabajador (de `config`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigSalida {
    /// Filas por vuelta.
    pub lote: i64,
    /// Intentos antes de cerrar con error.
    pub tope_intentos: i16,
    /// La espera del primer reintento; se duplica en cada uno (con tope de 1 hora).
    pub espera_base: Duration,
    /// Cuánto es de quien la tomó.
    pub arriendo: Duration,
    /// Lo enviado se purga después de esto (90 días).
    pub retencion: Duration,
}

impl Default for ConfigSalida {
    fn default() -> Self {
        Self {
            lote: 20,
            tope_intentos: 8,
            espera_base: Duration::seconds(30),
            arriendo: Duration::minutes(5),
            retencion: Duration::days(90),
        }
    }
}

/// La espera antes del intento `intentos + 1`: base × 2^(intentos−1), con tope de una hora.
pub fn espera(base: Duration, intentos: i16) -> Duration {
    let exponente = u32::try_from(intentos.saturating_sub(1)).unwrap_or(0).min(10);
    (base * 2_i32.pow(exponente)).min(Duration::hours(1))
}

/// El trabajador: una cola y un procesador.
pub struct TrabajadorDeSalida<C, P> {
    pub cola: C,
    pub procesador: P,
    pub config: ConfigSalida,
}

impl<C: ColaDelTrabajador, P: ProcesadorDeSalida> TrabajadorDeSalida<C, P> {
    /// Una vuelta: purga lo viejo, toma un lote y procesa cada fila. Devuelve cuántas procesó. Ninguna espera tiene una
    /// transacción abierta (ARCH-06): tomar, procesar y cerrar son pasos separados.
    pub async fn una_vuelta(&self, ahora: OffsetDateTime) -> Result<usize, ErrorAlmacen> {
        let purgadas = self.cola.purgar(ahora - self.config.retencion).await?;
        if purgadas > 0 {
            tracing::info!(
                purgadas,
                "cola de salida: purgadas las enviadas hace más de 90 días"
            );
        }
        let filas = self
            .cola
            .tomar(
                self.procesador.tipos(),
                self.config.lote,
                ahora,
                self.config.arriendo,
            )
            .await?;
        // Tomar ya descontó un intento a cada fila. Se procesan todas y el primer error llega al supervisor.
        let mut resultado = Ok(());
        for fila in &filas {
            let cierre = self.una(fila, ahora).await;
            resultado = resultado.and(cierre);
        }
        resultado.map(|()| filas.len())
    }

    /// Procesa una fila y la cierra, la reintenta o, al tope, la cierra con error y sin datos.
    async fn una(&self, fila: &SalidaTomada, ahora: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        match self.procesador.procesar(fila).await {
            FinDeSalida::Hecho { contenido_sin_datos } => {
                self.cola.hecho(fila, &contenido_sin_datos, ahora).await
            }
            FinDeSalida::Imposible {
                motivo,
                contenido_sin_datos,
            } => {
                tracing::warn!(
                    tipo = fila.tipo.como_texto(),
                    motivo,
                    "cola de salida: fila imposible"
                );
                self.cola.imposible(fila, motivo, &contenido_sin_datos).await
            }
            FinDeSalida::Reintentar { motivo } if fila.intentos >= self.config.tope_intentos => {
                tracing::warn!(
                    tipo = fila.tipo.como_texto(),
                    motivo,
                    intentos = fila.intentos,
                    "cola de salida: tope de intentos"
                );
                self.cola
                    .imposible(fila, "tope_de_intentos", &self.procesador.sin_datos(fila))
                    .await
            }
            FinDeSalida::Reintentar { motivo } => {
                tracing::info!(
                    tipo = fila.tipo.como_texto(),
                    motivo,
                    intentos = fila.intentos,
                    "cola de salida: se reintenta"
                );
                self.cola
                    .reintentar(fila, ahora + espera(self.config.espera_base, fila.intentos))
                    .await
            }
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use kernel::EmpresaId;
    use std::sync::Mutex;
    use uuid::Uuid;

    /// Una cola en memoria que anota cómo cerró cada fila.
    #[derive(Default)]
    struct Cola {
        filas: Mutex<Vec<SalidaTomada>>,
        cierres: Mutex<Vec<(String, String)>>,
        falla_al_cerrar: Option<Uuid>,
    }

    impl ColaDelTrabajador for Cola {
        async fn tomar(
            &self,
            tipos: &[TipoSalida],
            _: i64,
            _: OffsetDateTime,
            _: Duration,
        ) -> Result<Vec<SalidaTomada>, ErrorAlmacen> {
            Ok(self
                .filas
                .lock()
                .unwrap()
                .iter()
                .filter(|f| tipos.contains(&f.tipo))
                .cloned()
                .collect())
        }
        /// Simula un error de persistencia limitado a una fila del lote.
        async fn hecho(&self, f: &SalidaTomada, c: &str, _: OffsetDateTime) -> Result<(), ErrorAlmacen> {
            if self.falla_al_cerrar == Some(f.id) {
                return Err(ErrorAlmacen::NoDisponible);
            }
            self.cierres.lock().unwrap().push(("hecho".into(), c.into()));
            Ok(())
        }
        async fn imposible(&self, _: &SalidaTomada, m: &'static str, c: &str) -> Result<(), ErrorAlmacen> {
            self.cierres.lock().unwrap().push((m.into(), c.into()));
            Ok(())
        }
        async fn reintentar(&self, _: &SalidaTomada, _: OffsetDateTime) -> Result<(), ErrorAlmacen> {
            self.cierres
                .lock()
                .unwrap()
                .push(("reintentar".into(), String::new()));
            Ok(())
        }
        async fn purgar(&self, _: OffsetDateTime) -> Result<u64, ErrorAlmacen> {
            Ok(0)
        }
    }

    struct Procesador(FinDeSalida);

    impl ProcesadorDeSalida for Procesador {
        fn tipos(&self) -> &'static [TipoSalida] {
            &[TipoSalida::RegistroCompleto]
        }
        async fn procesar(&self, _: &SalidaTomada) -> FinDeSalida {
            self.0.clone()
        }
        fn sin_datos(&self, _: &SalidaTomada) -> String {
            "{}".into()
        }
    }

    fn fila(tipo: TipoSalida, intentos: i16) -> SalidaTomada {
        SalidaTomada {
            id: Uuid::now_v7(),
            empresa: EmpresaId::desde(Uuid::now_v7()),
            tipo,
            entidad: Uuid::now_v7(),
            contenido: r#"{"nombre":"Ana"}"#.into(),
            intentos,
        }
    }

    async fn vuelta(fin: FinDeSalida, intentos: i16) -> Vec<(String, String)> {
        let cola = Cola::default();
        cola.filas.lock().unwrap().extend([
            fila(TipoSalida::RegistroCompleto, intentos),
            fila(TipoSalida::MetaLead, 1),
        ]);
        let t = TrabajadorDeSalida {
            cola,
            procesador: Procesador(fin),
            config: ConfigSalida::default(),
        };
        assert_eq!(
            t.una_vuelta(OffsetDateTime::now_utc()).await.unwrap(),
            1,
            "solo toma los tipos que procesa"
        );
        t.cola.cierres.into_inner().unwrap()
    }

    #[tokio::test]
    async fn hecho_cierra_con_el_contenido_sin_datos_y_un_fallo_se_reintenta_hasta_el_tope() {
        // Aceptación: 024-A61
        let hecho = vuelta(
            FinDeSalida::Hecho {
                contenido_sin_datos: "{}".into(),
            },
            1,
        )
        .await;
        assert_eq!(hecho, vec![("hecho".to_owned(), "{}".to_owned())]);
        let otra = vuelta(FinDeSalida::Reintentar { motivo: "almacen" }, 1).await;
        assert_eq!(otra[0].0, "reintentar");
        let tope = vuelta(FinDeSalida::Reintentar { motivo: "almacen" }, 8).await;
        assert_eq!(
            tope,
            vec![("tope_de_intentos".to_owned(), "{}".to_owned())],
            "al tope se cierra sin datos"
        );
    }

    /// Un cierre fallido llega al supervisor y las demás filas tomadas consumen su intento procesándose.
    #[tokio::test]
    async fn un_cierre_fallido_no_abandona_el_resto_del_lote() {
        // Aceptación: 024-A61
        let primera = fila(TipoSalida::RegistroCompleto, 1);
        let cola = Cola {
            falla_al_cerrar: Some(primera.id),
            filas: Mutex::new(vec![primera, fila(TipoSalida::RegistroCompleto, 1)]),
            ..Cola::default()
        };
        let t = TrabajadorDeSalida {
            cola,
            procesador: Procesador(FinDeSalida::Hecho {
                contenido_sin_datos: "{}".into(),
            }),
            config: ConfigSalida::default(),
        };
        assert_eq!(
            t.una_vuelta(OffsetDateTime::now_utc()).await,
            Err(ErrorAlmacen::NoDisponible)
        );
        assert_eq!(
            t.cola.cierres.into_inner().unwrap(),
            vec![("hecho".into(), "{}".into())]
        );
    }

    #[test]
    fn la_espera_crece_y_tiene_tope() {
        let b = Duration::seconds(30);
        assert_eq!(espera(b, 1), Duration::seconds(30));
        assert_eq!(espera(b, 2), Duration::seconds(60));
        assert_eq!(espera(b, 4), Duration::seconds(240));
        assert_eq!(espera(b, 30), Duration::hours(1));
    }
}

mod recepcion;
pub use recepcion::{
    AvisoConError, Avisos, Canales, Empresas, ErrorAviso, Recibido, RecibirAvisos, ServicioAvisos,
};
mod trabajador;
pub use trabajador::{ColaDeAvisos, ReservaAviso, TrabajadorDeAvisos};
