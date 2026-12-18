//! Graph local para la 024. Solo recibe un origen de loopback y una credencial de ensayo.
use anuncios_api::{CuentaAnunciosId, DestinoMeta};
use anuncios_application::pixel::{
    Conteo, CuentaMeta, Estadisticas, FalloPixel, PixelDisponible, ReservaPixel,
};
use anuncios_domain::{NuevoRecurso, evento_de_pixel};
use kernel::EmpresaId;
use plataforma::cliente_http::ClienteHttp;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

type Cache = HashMap<(EmpresaId, CuentaAnunciosId), (Instant, Vec<PixelDisponible>)>;
const VIGENCIA: Duration = Duration::from_secs(300);
const INVALIDA: FalloPixel = FalloPixel::RespuestaInvalida;

pub struct GraphPixel {
    cliente: ClienteHttp,
    origen: Option<SocketAddr>,
    token: String,
    cache: Mutex<Cache>,
}

impl GraphPixel {
    /// Acepta solo el simulador. Una base vacía o externa deja desactivadas las solicitudes.
    pub fn nuevo(cliente: ClienteHttp, base: String, token: String) -> Self {
        let origen = plataforma::config::MetaLocal::origen(&base);
        Self {
            cliente,
            origen,
            token,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// La lista y las estadísticas usan el mismo simulador y jamás siguen enlaces de la respuesta.
    async fn datos(&self, ruta: &str) -> Result<Vec<Value>, FalloPixel> {
        let origen = self.origen.ok_or(FalloPixel::NoDisponible)?;
        let credencial = format!("Bearer {}", self.token);
        let respuesta = self
            .cliente
            .get_json(
                &format!("http://{origen}/{ruta}"),
                &[("authorization", &credencial)],
            )
            .await
            .map_err(|_| FalloPixel::NoDisponible)?;
        match respuesta.estado {
            200 => (),
            401 | 403 => return Err(FalloPixel::SinAcceso),
            _ => return Err(FalloPixel::NoDisponible),
        }
        datos_de_respuesta(&respuesta.cuerpo)
    }

    /// Comprueba la referencia antes de usar la caché o la credencial única del laboratorio.
    fn autorizar(&self, referencia: &str) -> Result<(), FalloPixel> {
        if referencia != "meta_b3_local" || self.token.is_empty() {
            return Err(FalloPixel::SinAcceso);
        }
        Ok(())
    }
}

impl Estadisticas for GraphPixel {
    /// Solicita solo agregados por evento y hora. El identificador viene del recurso, nunca de la URL pública.
    async fn contar(&self, destino: &DestinoMeta, reserva: &ReservaPixel) -> Result<Vec<Conteo>, FalloPixel> {
        self.autorizar(&destino.secreto_ref)?;
        if !destino.id_meta.bytes().all(|b| b.is_ascii_digit()) || destino.id_meta.is_empty() {
            return Err(INVALIDA);
        }
        let ruta = format!(
            "{}/stats?aggregation=event&start_time={}&end_time={}",
            destino.id_meta, reserva.desde, reserva.hasta
        );
        conteos(self.datos(&ruta).await?, reserva.desde, reserva.hasta)
    }

    /// Separa la caché por empresa y cuenta, y libera el mutex antes de pedir los datos.
    async fn lista(&self, cuenta: &CuentaMeta) -> Result<Vec<PixelDisponible>, FalloPixel> {
        self.autorizar(&cuenta.secreto_ref)?;
        let clave = (cuenta.empresa, cuenta.cuenta);
        if let Some((_, lista)) = self
            .cache
            .lock()
            .map_err(|_| FalloPixel::NoDisponible)?
            .get(&clave)
            .filter(|(desde, _)| desde.elapsed() < VIGENCIA)
        {
            return Ok(lista.clone());
        }
        let numero = cuenta
            .id_externo
            .strip_prefix("act_")
            .unwrap_or(&cuenta.id_externo);
        if numero.is_empty() || !numero.bytes().all(|b| b.is_ascii_digit()) {
            return Err(INVALIDA);
        }
        let datos = self
            .datos(&format!("act_{numero}/adspixels?fields=id,name"))
            .await?;
        if datos.len() > 500 {
            return Err(INVALIDA);
        }
        let mut lista = Vec::new();
        for dato in datos {
            let id = dato["id"].as_str().ok_or(INVALIDA)?;
            let nombre = dato["name"].as_str().ok_or(INVALIDA)?;
            let Ok(NuevoRecurso::Pixel { id_meta, nombre }) = NuevoRecurso::pixel(id, nombre) else {
                return Err(INVALIDA);
            };
            lista.push(PixelDisponible { id_meta, nombre });
        }
        let mut cache = self.cache.lock().map_err(|_| FalloPixel::NoDisponible)?;
        cache.retain(|_, (desde, _)| desde.elapsed() < VIGENCIA);
        if cache.len() < 128 {
            cache.insert(clave, (Instant::now(), lista.clone()));
        }
        Ok(lista)
    }
}

/// Exige la colección completa, incluso si la respuesta inválida es un escalar o una lista.
fn datos_de_respuesta(bytes: &[u8]) -> Result<Vec<Value>, FalloPixel> {
    let mut cuerpo: Value = serde_json::from_slice(bytes).map_err(|_| INVALIDA)?;
    if cuerpo.get("error").is_some() || cuerpo["paging"].get("next").is_some() {
        return Err(INVALIDA);
    }
    match cuerpo.get_mut("data").map(Value::take) {
        Some(Value::Array(datos)) => Ok(datos),
        _ => Err(INVALIDA),
    }
}

/// Un lote ambiguo o inválido falla entero. Solo conserva el evento permitido y su conteo.
fn conteos(datos: Vec<Value>, desde: i64, hasta: i64) -> Result<Vec<Conteo>, FalloPixel> {
    if datos.len() > 169 {
        return Err(INVALIDA);
    }
    let mut horas = HashSet::new();
    let mut lote = Vec::new();
    for bloque in datos {
        let hora = bloque["start_time"].as_i64().ok_or(INVALIDA)?;
        let filas = bloque["data"].as_array().ok_or(INVALIDA)?;
        if bloque["aggregation"] != "event"
            || hora % 3600 != 0
            || hora < desde - desde % 3600
            || hora > hasta
            || !horas.insert(hora)
            || filas.len() > 100
        {
            return Err(INVALIDA);
        }
        let mut vistos = HashSet::new();
        for fila in filas {
            let evento = fila["event"].as_str().ok_or(INVALIDA)?;
            if !evento_de_pixel(evento) {
                continue;
            }
            let conteo = fila["count"].as_i64().ok_or(INVALIDA)?;
            if conteo < 0 || !vistos.insert(evento) {
                return Err(INVALIDA);
            }
            lote.push(Conteo {
                evento: evento.into(),
                hora,
                conteo,
            });
        }
    }
    Ok(lote)
}

#[cfg(test)]
mod pruebas {
    use super::{
        CuentaAnunciosId, CuentaMeta, EmpresaId, Estadisticas, FalloPixel, GraphPixel, PixelDisponible,
        VIGENCIA, conteos, datos_de_respuesta,
    };
    use plataforma::cliente_http::{ClienteHttp, TopesHttp};
    use serde_json::json;
    use std::time::{Duration, Instant};
    use uuid::Uuid;

    /// No se persisten nombres libres, horas futuras, conteos negativos ni lotes incompletos.
    #[test]
    fn filtra_eventos_y_rechaza_datos_incoherentes() {
        // Seguridad: descartar la respuesta completa ante cualquier hora inválida.
        let mut datos = json!({"aggregation":"event","start_time":3600,"data":[{"event":"Lead","count":2},
            {"event":"PageView","count":3},{"event":"Etapa_A_Entro","count":4},{"event":"telefono","count":5}]});
        let leidos = conteos(vec![datos.clone()], 1800, 5400);
        assert!(matches!(leidos,Ok(ref filas) if filas.len()==3 && filas[2].conteo==4));
        assert!(conteos(vec![datos.clone(), datos.clone()], 0, 5400).is_err());
        assert!(conteos(vec![datos.clone()], 0, 3500).is_err());
        datos["data"][0]["count"] = json!(-1);
        assert!(conteos(vec![datos], 0, 5400).is_err());
    }

    /// El conector no sigue enlaces de Graph ni acepta una colección parcial en un error.
    #[test]
    fn exige_una_respuesta_completa() {
        // Seguridad: una respuesta inválida no causa pánico ni permite redirigir la petición.
        for invalida in [
            "[]",
            "null",
            "42",
            r#"{"data":[],"error":{}}"#,
            r#"{"data":[],"paging":{"next":"otro"}}"#,
        ] {
            assert!(datos_de_respuesta(invalida.as_bytes()).is_err());
        }
        assert_eq!(datos_de_respuesta(br#"{"data":[]}"#), Ok(vec![]));
    }

    /// Simula el paso de cinco minutos sin esperar ni contactar un proveedor.
    #[tokio::test]
    #[allow(clippy::unwrap_used)]
    async fn cache_por_empresa_y_referencia_local() {
        // Seguridad: una cuenta de otra empresa o sin referencia local no puede reutilizar la lista.
        let cliente = ClienteHttp::local(TopesHttp {
            tiempo: Duration::from_secs(1),
            a_la_vez: 1,
            max_bytes: 128,
        })
        .unwrap();
        let graph = GraphPixel::nuevo(cliente, "http://192.0.2.5:9010".into(), "ficticio".into());
        assert!(graph.origen.is_none());
        let mut cuenta = CuentaMeta {
            empresa: EmpresaId::desde(Uuid::now_v7()),
            cuenta: CuentaAnunciosId::desde(Uuid::now_v7()),
            id_externo: "act_1".into(),
            secreto_ref: "meta_b3_local".into(),
        };
        let clave = (cuenta.empresa, cuenta.cuenta);
        graph.cache.lock().unwrap().insert(
            clave,
            (
                Instant::now(),
                vec![PixelDisponible {
                    id_meta: "2".into(),
                    nombre: "Prueba".into(),
                }],
            ),
        );
        assert_eq!(graph.lista(&cuenta).await.unwrap()[0].id_meta, "2");
        cuenta.empresa = EmpresaId::desde(Uuid::now_v7());
        assert!(matches!(
            graph.lista(&cuenta).await,
            Err(FalloPixel::NoDisponible)
        ));
        cuenta.empresa = clave.0;
        cuenta.secreto_ref = "ajena".into();
        assert!(matches!(graph.lista(&cuenta).await, Err(FalloPixel::SinAcceso)));
        cuenta.secreto_ref = "meta_b3_local".into();
        graph.cache.lock().unwrap().get_mut(&clave).unwrap().0 = Instant::now() - VIGENCIA;
        assert!(matches!(
            graph.lista(&cuenta).await,
            Err(FalloPixel::NoDisponible)
        ));
    }
}
