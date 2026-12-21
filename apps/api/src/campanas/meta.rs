//! Composición de B3. Los adaptadores de red solo reciben el origen construido a partir del puerto local.
use super::{ConsultasDeEmpresas, Publico, VueltaDeSalida};
use crate::trabajador_publicaciones::{ConfigTrabajador, lanzar};
use crate::{ComandosDeSeguimiento, consulta_de_canales};
use anuncios_outbound::DestinosMetaPg;
use axum::Router;
use campanas_application::ActualizarPixel;
use captacion_outbound::{ConversionesMeta, avisos::LeadAds};
use empresas_api::ConsultaEmpresas;
use integraciones_outbound::CredencialesPg;
use kernel::{ErrorAlmacen, Limite};
use plataforma::cliente_http::{ClienteHttp, TopesHttp};
use plataforma::config::{Captacion, MetaLocal};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use tokio::{sync::watch, task::JoinHandle};
use webhooks_application::{ConfigSalida, ServicioAvisos, TrabajadorDeAvisos, TrabajadorDeSalida};
use webhooks_outbound::{AvisosPg, CanalesPorApi, ColaDeSalidaPg, EmpresasPorApi};

const REFERENCIA: &str = "meta_b3_local";

/// Los destinos de Meta con la credencial de integraciones: los usan las conversiones y la lectura de Pixels.
pub(super) fn destinos(pool: &PgPool) -> DestinosMetaPg<CredencialesPg> {
    DestinosMetaPg::nuevo(pool.clone(), CredencialesPg::nuevo(pool.clone()))
}

/// El cliente de los tres adaptadores comparte el semáforo, el límite y el origen de pruebas.
pub(super) fn cliente() -> Result<ClienteHttp, identidad_outbound::ErrorConfig> {
    ClienteHttp::local(TopesHttp {
        a_la_vez: 5,
        tiempo: Duration::from_secs(15),
        max_bytes: 1024 * 1024,
    })
    .map_err(|e| identidad_outbound::ErrorConfig::Http(e.to_string()))
}

/// La firma vacía impide aceptar avisos si el servicio arrancó sin la configuración de prueba.
pub(super) fn rutas(
    pool: &PgPool,
    empresas: &Arc<ConsultasDeEmpresas>,
    meta: Option<&MetaLocal>,
) -> (Router, Router) {
    let servicio = Arc::new(ServicioAvisos::nuevo(
        AvisosPg::nuevo(pool.clone()),
        CanalesPorApi(consulta_de_canales(pool)),
        EmpresasPorApi(Arc::clone(empresas)),
        meta.map(|m| m.firma.clone()).unwrap_or_default(),
        meta.map(|m| m.verificacion.clone()).unwrap_or_default(),
    ));
    (
        webhooks_inbound::rutas(Arc::clone(&servicio)),
        webhooks_inbound::rutas_publicas(servicio),
    )
}

/// El supervisor cancela las llamadas en curso y deja que la reserva expire al interrumpir un pedido.
fn politica(nombre: &'static str, intervalo: Duration) -> ConfigTrabajador {
    ConfigTrabajador {
        nombre,
        intervalo,
        por_vuelta: 1,
        espera_tras_error: Duration::from_secs(5),
        espera_maxima: Duration::from_secs(300),
    }
}

/// Las páginas se leen por la API de empresas sin mantener transacciones durante una consulta al simulador.
async fn recorrer<P: ActualizarPixel>(
    empresas: &ConsultasDeEmpresas,
    pixeles: &P,
    intervalo: Duration,
) -> Result<VueltaDeSalida, ErrorAlmacen> {
    const TAMANO: u16 = 100;
    let mut despues = None;
    loop {
        let pagina = empresas.ids(despues, Limite::desde(Some(TAMANO))).await?;
        for &empresa in &pagina {
            if pixeles.periodica(empresa, intervalo).await.is_err() {
                tracing::warn!(%empresa, "no se pudo actualizar el Pixel de la empresa");
            }
        }
        if pagina.len() < usize::from(TAMANO) {
            return Ok(VueltaDeSalida(0));
        }
        despues = pagina.last().copied();
    }
}

/// Las referencias se comparten con el receptor de registro y con el trabajador de campañas.
pub(super) struct Servicios<'a> {
    pub pool: &'a PgPool,
    pub empresas: &'a Arc<ConsultasDeEmpresas>,
    pub seguimiento: &'a Arc<ComandosDeSeguimiento>,
    pub publico: &'a Arc<Publico>,
    pub http: ClienteHttp,
}

impl Servicios<'_> {
    /// Se inicia cada tarea solo cuando tiene una señal de apagado que la aplicación pueda esperar.
    pub fn iniciar<P: ActualizarPixel + 'static>(
        self,
        config: &Captacion,
        apagado: Option<&watch::Receiver<bool>>,
        pixeles: Arc<P>,
    ) -> Vec<JoinHandle<()>> {
        let (Some(m), Some(fin)) = (config.meta.as_ref(), apagado) else {
            return Vec::new();
        };
        let mut activos = Vec::new();
        if let Some(intervalo) = m.lectura {
            let empresas = Arc::clone(self.empresas);
            activos.push(lanzar(
                move || {
                    let empresas = Arc::clone(&empresas);
                    let pixeles = Arc::clone(&pixeles);
                    async move { recorrer(&empresas, &*pixeles, intervalo).await }
                },
                politica("pixel", intervalo),
                fin.clone(),
            ));
        }
        if let Some(intervalo) = config.intervalo_salida {
            activos.push(self.avisos(m, intervalo, fin.clone()));
            activos.push(self.conversiones(m, intervalo, fin.clone()));
        }
        activos
    }

    /// Cada reserva procesa un aviso. Un fallo de Graph no frena la conversión de otro registro.
    fn avisos(&self, m: &MetaLocal, intervalo: Duration, fin: watch::Receiver<bool>) -> JoinHandle<()> {
        let trabajador = Arc::new(TrabajadorDeAvisos {
            cola: AvisosPg::nuevo(self.pool.clone()),
            empresas: EmpresasPorApi(Arc::clone(self.empresas)),
            config: ConfigSalida {
                lote: 1,
                ..ConfigSalida::default()
            },
            procesador: LeadAds {
                campanas: Arc::clone(self.publico),
                seguimiento: Arc::clone(self.seguimiento),
                integraciones: CredencialesPg::nuevo(self.pool.clone()),
                http: self.http.clone(),
                base: m.base(),
                referencia: REFERENCIA.into(),
                token: m.token.clone(),
            },
        });
        lanzar(
            move || {
                let t = Arc::clone(&trabajador);
                async move {
                    t.una_vuelta(time::OffsetDateTime::now_utc())
                        .await
                        .map(VueltaDeSalida)
                }
            },
            politica("avisos-meta", intervalo),
            fin,
        )
    }

    /// Toma únicamente las conversiones. Las recuperaciones de registro tienen su propio procesador.
    fn conversiones(&self, m: &MetaLocal, intervalo: Duration, fin: watch::Receiver<bool>) -> JoinHandle<()> {
        let trabajador = Arc::new(TrabajadorDeSalida {
            cola: ColaDeSalidaPg::nuevo(self.pool.clone()),
            config: ConfigSalida {
                lote: 1,
                ..ConfigSalida::default()
            },
            procesador: ConversionesMeta::nuevo(
                Arc::clone(self.publico),
                Arc::new(destinos(self.pool)),
                self.http.clone(),
                m.base(),
                REFERENCIA.into(),
                m.token.clone(),
            ),
        });
        lanzar(
            move || {
                let t = Arc::clone(&trabajador);
                async move {
                    t.una_vuelta(time::OffsetDateTime::now_utc())
                        .await
                        .map(VueltaDeSalida)
                }
            },
            politica("conversiones-meta", intervalo),
            fin,
        )
    }
}
