//! Dobles en memoria de los puertos de IA, con el mismo contrato que los adaptadores reales (LSP): rutas y conexiones que
//! comparten estado, ejecuciones, turnos, hora fija, la cola y los proveedores de mentira.
#![allow(dead_code)]

use ia_api::{
    Consumo, ErrorVincular, ImagenGenerada, PedidoImagen, PedidoTexto, RespuestaTexto,
    TrabajoId as TrabajoIdApi, TrabajoTomado,
};
use ia_application::{
    CambioConexion, CierreEjecucion, ColaDeTrabajos, ConexionVista, Destino, EjecucionId, ErrorProveedor,
    GuardarConexion, GuardarEjecucion, GuardarTrabajo, LeerRutas, NuevaEjecucion, ProveedorImagen,
    ProveedorTexto, Reloj, ResultadoCola, RutaVista, TurnosDeConexion,
};
use ia_domain::{
    ConexionId, EstadoConexion, EstadoTrabajo, Metodo, NuevoTrabajo, Orden, Proveedor, TareaIa, Toma,
    Trabajo, TrabajoId,
};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use time::OffsetDateTime;
use uuid::Uuid;

/// La hora de la prueba (2026-12-15 12:00 UTC): solo cambia si la prueba mueve el reloj.
pub fn inicio() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_797_336_000).unwrap()
}

pub fn empresa() -> EmpresaId {
    EmpresaId::desde(Uuid::from_u128(100))
}

pub fn marca(n: u128) -> MarcaId {
    MarcaId::desde(Uuid::from_u128(n))
}

pub fn conexion_id(n: u128) -> ConexionId {
    ConexionId::desde(Uuid::from_u128(n))
}

/// Reloj que la prueba puede mover.
#[derive(Clone)]
pub struct RelojFijo(Arc<Mutex<OffsetDateTime>>);

impl Default for RelojFijo {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(inicio())))
    }
}

impl RelojFijo {
    pub fn avanzar(&self, segundos: i64) {
        let mut h = self.0.lock().unwrap();
        *h += time::Duration::seconds(segundos);
    }
}

impl Reloj for RelojFijo {
    fn ahora(&self) -> OffsetDateTime {
        *self.0.lock().unwrap()
    }
}

/// Una conexión de prueba con su referencia de secreto `secreto-<n>`.
pub fn conexion(
    n: u128,
    metodo: Metodo,
    estado: EstadoConexion,
    cupo: Option<OffsetDateTime>,
) -> ConexionVista {
    ConexionVista {
        id: conexion_id(n),
        proveedor: Proveedor::Openai,
        metodo,
        estado,
        cupo_vuelve_en: cupo,
        secreto_ref: Some(format!("secreto-{n}")),
    }
}

/// La suscripción activa.
pub fn suscripcion(n: u128) -> ConexionVista {
    conexion(n, Metodo::Siwc, EstadoConexion::Activa, None)
}

/// Una clave de API activa (de pago).
pub fn clave_api(n: u128) -> ConexionVista {
    conexion(n, Metodo::ClaveApi, EstadoConexion::Activa, None)
}

/// Una ruta guardada: tarea, marca, orden, modelo y la conexión a la que apunta.
type RutaGuardada = (TareaIa, Option<MarcaId>, Orden, String, ConexionId);

/// Rutas y conexiones que comparten estado: cambiar una conexión se ve en la siguiente lectura, como en la base.
#[derive(Clone, Default)]
pub struct Mundo {
    rutas: Arc<Mutex<Vec<RutaGuardada>>>,
    conexiones: Arc<Mutex<HashMap<ConexionId, ConexionVista>>>,
    pub cambios: Arc<Mutex<Vec<CambioConexion>>>,
}

impl Mundo {
    /// Agrega una ruta (y su conexión, si es nueva).
    pub fn ruta(
        self,
        tarea: TareaIa,
        marca: Option<MarcaId>,
        orden: Orden,
        modelo: &str,
        c: ConexionVista,
    ) -> Self {
        self.rutas
            .lock()
            .unwrap()
            .push((tarea, marca, orden, modelo.to_owned(), c.id));
        self.conexiones.lock().unwrap().insert(c.id, c);
        self
    }

    pub fn conexion(&self, n: u128) -> ConexionVista {
        self.conexiones.lock().unwrap()[&conexion_id(n)].clone()
    }

    pub fn estado(&self, n: u128) -> EstadoConexion {
        self.conexion(n).estado
    }
}

impl LeerRutas for Mundo {
    async fn rutas(
        &self,
        _empresa: EmpresaId,
        tarea: TareaIa,
        marca: Option<MarcaId>,
    ) -> Result<Vec<RutaVista>, ErrorAlmacen> {
        let conexiones = self.conexiones.lock().unwrap();
        Ok(self
            .rutas
            .lock()
            .unwrap()
            .iter()
            .filter(|(t, m, ..)| *t == tarea && (m.is_none() || *m == marca))
            .map(|(t, m, o, modelo, c)| RutaVista {
                tarea: *t,
                marca: *m,
                orden: *o,
                modelo: modelo.clone(),
                conexion: conexiones[c].clone(),
            })
            .collect())
    }
}

impl GuardarConexion for Mundo {
    async fn cambiar_estado(
        &self,
        _empresa: EmpresaId,
        cambio: CambioConexion,
    ) -> Result<bool, ErrorAlmacen> {
        let mut conexiones = self.conexiones.lock().unwrap();
        let c = conexiones.get_mut(&cambio.conexion).unwrap();
        if c.estado != cambio.antes {
            return Ok(false);
        }
        c.estado = cambio.despues;
        c.cupo_vuelve_en = cambio.cupo_vuelve_en;
        self.cambios.lock().unwrap().push(cambio);
        Ok(true)
    }
}

/// Las ejecuciones que se abrieron y cómo se cerraron.
#[derive(Clone, Default)]
pub struct Ejecuciones {
    pub abiertas: Arc<Mutex<Vec<NuevaEjecucion>>>,
    pub cierres: Arc<Mutex<Vec<CierreEjecucion>>>,
    /// Si es `true`, `abrir` falla (la base no responde).
    pub fallar_al_abrir: Arc<Mutex<bool>>,
}

impl GuardarEjecucion for Ejecuciones {
    async fn abrir(&self, _empresa: EmpresaId, nueva: &NuevaEjecucion) -> Result<EjecucionId, ErrorAlmacen> {
        if *self.fallar_al_abrir.lock().unwrap() {
            return Err(ErrorAlmacen::NoDisponible);
        }
        let mut abiertas = self.abiertas.lock().unwrap();
        abiertas.push(nueva.clone());
        Ok(EjecucionId(Uuid::from_u128(abiertas.len() as u128)))
    }

    async fn cerrar(
        &self,
        _empresa: EmpresaId,
        _ejecucion: EjecucionId,
        cierre: &CierreEjecucion,
    ) -> Result<(), ErrorAlmacen> {
        self.cierres.lock().unwrap().push(cierre.clone());
        Ok(())
    }
}

/// Un semáforo por conexión, como el adaptador real.
#[derive(Clone, Default)]
pub struct Turnos(Arc<Mutex<HashMap<ConexionId, Arc<tokio::sync::Semaphore>>>>);

impl TurnosDeConexion for Turnos {
    type Turno = tokio::sync::OwnedSemaphorePermit;

    async fn tomar(&self, conexion: ConexionId) -> Self::Turno {
        let s = self
            .0
            .lock()
            .unwrap()
            .entry(conexion)
            .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(1)))
            .clone();
        s.acquire_owned().await.unwrap()
    }
}

/// Una respuesta guionada del proveedor de mentira.
pub type Respuesta = Result<Consumo, ErrorProveedor>;

/// Un proveedor de mentira para texto e imagen: responde según un guion por referencia de secreto (la primera respuesta
/// guionada de esa conexión, y cuando se acaban, una buena), cuenta las llamadas y mide cuántas van a la vez.
#[derive(Clone, Default)]
pub struct Proveedores {
    guion: Arc<Mutex<HashMap<String, VecDeque<Respuesta>>>>,
    pub llamadas: Arc<Mutex<Vec<Destino>>>,
    en_vuelo: Arc<AtomicUsize>,
    pub maximo_en_vuelo: Arc<AtomicUsize>,
    /// Cuánto tarda cada llamada (para que dos pedidos se solapen).
    pub demora: Duration,
}

pub const CONSUMO_BUENO: Consumo = Consumo {
    tokens_entrada: 120,
    tokens_salida: 30,
    costo_usd: Some(0.5),
};

impl Proveedores {
    pub fn con_demora(demora: Duration) -> Self {
        Self {
            demora,
            ..Self::default()
        }
    }

    /// La próxima llamada a la conexión `n` responde `respuesta`.
    pub fn guion(&self, n: u128, respuesta: Respuesta) {
        self.guion
            .lock()
            .unwrap()
            .entry(format!("secreto-{n}"))
            .or_default()
            .push_back(respuesta);
    }

    /// Cuántas llamadas recibió la conexión `n`.
    pub fn llamadas_a(&self, n: u128) -> usize {
        let ref_ = format!("secreto-{n}");
        self.llamadas
            .lock()
            .unwrap()
            .iter()
            .filter(|d| d.referencia_secreto == ref_)
            .count()
    }

    /// Registra la llamada, la mantiene `demora` y devuelve lo guionado.
    async fn responder(&self, destino: &Destino) -> Respuesta {
        self.llamadas.lock().unwrap().push(destino.clone());
        let ahora = self.en_vuelo.fetch_add(1, Ordering::SeqCst) + 1;
        self.maximo_en_vuelo.fetch_max(ahora, Ordering::SeqCst);
        tokio::time::sleep(self.demora).await;
        self.en_vuelo.fetch_sub(1, Ordering::SeqCst);
        self.guion
            .lock()
            .unwrap()
            .get_mut(&destino.referencia_secreto)
            .and_then(VecDeque::pop_front)
            .unwrap_or(Ok(CONSUMO_BUENO))
    }
}

impl ProveedorTexto for Proveedores {
    async fn texto(
        &self,
        destino: &Destino,
        _pedido: &PedidoTexto,
    ) -> Result<RespuestaTexto, ErrorProveedor> {
        let consumo = self.responder(destino).await?;
        Ok(RespuestaTexto {
            texto: format!("texto de {}", destino.modelo),
            consumo,
        })
    }
}

impl ProveedorImagen for Proveedores {
    async fn imagen(
        &self,
        destino: &Destino,
        _pedido: &PedidoImagen,
    ) -> Result<ImagenGenerada, ErrorProveedor> {
        let consumo = self.responder(destino).await?;
        Ok(ImagenGenerada {
            png: vec![0x89, b'P', b'N', b'G'],
            consumo,
        })
    }
}

/// La cola en memoria: guarda trabajos del dominio y aplica sus mismas transiciones. El segundo campo es la publicación que cada
/// trabajo tiene conectada (`ia_trabajos.publicacion_id`), por id de trabajo: vacío al encolar.
#[derive(Clone, Default)]
pub struct ColaEnMemoria(Arc<Mutex<Vec<Trabajo>>>, Arc<Mutex<HashMap<Uuid, Uuid>>>);

impl ColaEnMemoria {
    /// La publicación que el trabajo tiene conectada, si la tiene.
    pub fn publicacion_de(&self, trabajo: Uuid) -> Option<Uuid> {
        self.1.lock().unwrap().get(&trabajo).copied()
    }

    pub fn filas(&self) -> Vec<Trabajo> {
        self.0.lock().unwrap().clone()
    }

    pub fn una(&self) -> Trabajo {
        let f = self.filas();
        assert_eq!(f.len(), 1, "se esperaba un solo trabajo");
        f[0].clone()
    }
}

impl GuardarTrabajo for ColaEnMemoria {
    async fn encolar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoTrabajo,
        _ahora: OffsetDateTime,
    ) -> Result<TrabajoIdApi, ErrorAlmacen> {
        let mut filas = self.0.lock().unwrap();
        if let Some(t) = filas
            .iter()
            .find(|t| t.empresa() == empresa && t.nuevo().clave() == nuevo.clave())
        {
            return Ok(TrabajoIdApi::desde(t.id().valor()));
        }
        let id = TrabajoId::desde(Uuid::from_u128(filas.len() as u128 + 1));
        filas.push(Trabajo::encolar(id, empresa, nuevo.clone()));
        Ok(TrabajoIdApi::desde(id.valor()))
    }

    async fn vincular_publicacion(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoIdApi,
        publicacion: Uuid,
        _ahora: OffsetDateTime,
    ) -> Result<(), ErrorVincular> {
        self.conectar(empresa, trabajo, publicacion)
    }
}

impl ColaEnMemoria {
    /// Lo que hace la base con `vincular_publicacion`: solo el trabajo de esa empresa, una vez y con la misma publicación como
    /// repetición.
    fn conectar(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoIdApi,
        publicacion: Uuid,
    ) -> Result<(), ErrorVincular> {
        let filas = self.0.lock().unwrap();
        if !filas
            .iter()
            .any(|t| t.empresa() == empresa && t.id().valor() == trabajo.valor())
        {
            return Err(ErrorVincular::TrabajoNoExiste);
        }
        match self.1.lock().unwrap().entry(trabajo.valor()) {
            Entry::Vacant(v) => {
                v.insert(publicacion);
                Ok(())
            }
            Entry::Occupied(o) if *o.get() == publicacion => Ok(()),
            Entry::Occupied(_) => Err(ErrorVincular::YaVinculado),
        }
    }
}

impl ColaDeTrabajos for ColaEnMemoria {
    async fn tomar_siguiente(
        &self,
        ahora: OffsetDateTime,
        arriendo: Duration,
        tope_abandonos: i16,
    ) -> Result<Option<TrabajoTomado>, ErrorAlmacen> {
        let mut filas = self.0.lock().unwrap();
        for t in filas.iter_mut() {
            if !t.esta_listo(ahora) {
                continue;
            }
            if t.tomar(ahora, arriendo, tope_abandonos).unwrap() == Toma::Abandonado {
                continue;
            }
            return Ok(Some(TrabajoTomado {
                id: TrabajoIdApi::desde(t.id().valor()),
                empresa: t.empresa(),
                entrada: t.nuevo().entrada().to_owned(),
                intento: t.intentos(),
            }));
        }
        Ok(None)
    }

    async fn registrar(
        &self,
        trabajo: &TrabajoTomado,
        resultado: &ResultadoCola,
        ahora: OffsetDateTime,
    ) -> Result<bool, ErrorAlmacen> {
        let _ = ahora;
        let mut filas = self.0.lock().unwrap();
        let t = filas
            .iter_mut()
            .find(|t| t.id().valor() == trabajo.id.valor())
            .unwrap();
        let hecho = match resultado {
            ResultadoCola::Terminado(r) => t.terminar(trabajo.intento, r.clone()),
            ResultadoCola::Fallido(m) => t.fallar(trabajo.intento, *m),
            ResultadoCola::EsperaCupo(hasta) => t.esperar_cupo(trabajo.intento, *hasta),
        };
        Ok(hecho.is_ok())
    }
}

pub fn estado_de(t: &Trabajo) -> EstadoTrabajo {
    t.estado()
}
