//! Dobles en memoria con el mismo contrato que PostgreSQL (LSP): clave única, estados `pendiente`/`enviado`/`fallido`,
//! arriendo que corre el próximo intento, intentos que suben al tomar y un candado por intentos al registrar. El tiempo es
//! un reloj de mentira que la prueba adelanta. Solo para pruebas: si el candado se envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used, dead_code)]

use kernel::{EmpresaId, ErrorAlmacen};
use notificaciones_api::Encolado;
use notificaciones_application::ports::outbound::{ColaDeEnvios, EnviarCorreo, GuardarEnvio};
use notificaciones_domain::{
    DatosEnvio, Decision, Envio, EnvioId, EstadoEnvio, FalloEnvio, MOTIVO_SIN_INTENTOS, NuevoEnvio,
    PoliticaReintentos,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

/// Un envío guardado, como una fila de `notificaciones.envios`.
#[derive(Debug, Clone)]
pub struct Fila {
    pub id: EnvioId,
    pub empresa: EmpresaId,
    pub contenido: NuevoEnvio,
    pub estado: EstadoEnvio,
    pub intentos: u32,
    pub proximo: Duration,
    pub ultimo_error: Option<String>,
}

#[derive(Default)]
struct Estado {
    filas: Vec<Fila>,
    reloj: Duration,
    cae: bool,
}

/// La cola en memoria. Se clona para que la prueba mire lo mismo que usa el servicio.
#[derive(Default, Clone)]
pub struct ColaEnMemoria(Arc<Mutex<Estado>>);

impl ColaEnMemoria {
    /// Una cola cuyo almacén no responde.
    pub fn caida() -> Self {
        let c = Self::default();
        c.0.lock().unwrap().cae = true;
        c
    }

    /// Adelanta el reloj de mentira.
    pub fn avanzar(&self, d: Duration) {
        self.0.lock().unwrap().reloj += d;
    }

    /// Las filas tal como están.
    pub fn filas(&self) -> Vec<Fila> {
        self.0.lock().unwrap().filas.clone()
    }

    /// La única fila (la prueba espera exactamente una).
    pub fn una(&self) -> Fila {
        let f = self.filas();
        assert_eq!(f.len(), 1, "se esperaba una sola fila");
        f.into_iter().next().unwrap()
    }
}

impl GuardarEnvio for ColaEnMemoria {
    /// Como el `UNIQUE (clave)` de la base: la misma clave no se guarda dos veces.
    async fn encolar(&self, empresa: EmpresaId, nuevo: &NuevoEnvio) -> Result<Encolado, ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        if e.cae {
            return Err(ErrorAlmacen::NoDisponible);
        }
        if e.filas.iter().any(|f| f.contenido.clave() == nuevo.clave()) {
            return Ok(Encolado::YaEstaba);
        }
        let id = EnvioId::desde(Uuid::from_u128(e.filas.len() as u128 + 1));
        let proximo = e.reloj;
        e.filas.push(Fila {
            id,
            empresa,
            contenido: nuevo.clone(),
            estado: EstadoEnvio::Pendiente,
            intentos: 0,
            proximo,
            ultimo_error: None,
        });
        Ok(Encolado::Nuevo)
    }
}

impl ColaDeEnvios for ColaEnMemoria {
    /// Como el `UPDATE … SKIP LOCKED` de la base: primero falla los que ya no tienen intentos, después toma los pendientes
    /// cuyo momento llegó, sube sus intentos y los arrienda.
    async fn tomar_lote(
        &self,
        limite: u16,
        arriendo: Duration,
        politica: &PoliticaReintentos,
    ) -> Result<Vec<Envio>, ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        if e.cae {
            return Err(ErrorAlmacen::NoDisponible);
        }
        let ahora = e.reloj;
        for f in &mut e.filas {
            if f.estado == EstadoEnvio::Pendiente
                && f.proximo <= ahora
                && f.intentos >= politica.tope_intentos()
            {
                f.estado = EstadoEnvio::Fallido;
                f.ultimo_error = Some(MOTIVO_SIN_INTENTOS.into());
            }
        }
        let mut tomados = Vec::new();
        for f in &mut e.filas {
            if tomados.len() >= usize::from(limite) {
                break;
            }
            if f.estado == EstadoEnvio::Pendiente && f.proximo <= ahora {
                f.intentos += 1;
                f.proximo = ahora + arriendo;
                tomados.push(to_envio(f));
            }
        }
        Ok(tomados)
    }

    /// Solo se aplica si la fila sigue pendiente y con los mismos intentos con que se tomó.
    async fn registrar(&self, envio: &Envio, decision: &Decision) -> Result<bool, ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        if e.cae {
            return Err(ErrorAlmacen::NoDisponible);
        }
        let ahora = e.reloj;
        let Some(f) = e.filas.iter_mut().find(|f| {
            f.id == envio.id() && f.estado == EstadoEnvio::Pendiente && f.intentos == envio.intentos()
        }) else {
            return Ok(false);
        };
        match decision {
            Decision::Enviado => {
                f.estado = EstadoEnvio::Enviado;
                f.ultimo_error = None;
            }
            Decision::Reintentar { espera, motivo } => {
                f.proximo = ahora + *espera;
                f.ultimo_error = Some(motivo.como_texto().into());
            }
            Decision::Fallido { motivo } => {
                f.estado = EstadoEnvio::Fallido;
                f.ultimo_error = Some(motivo.como_texto().into());
            }
        }
        Ok(true)
    }

    /// Devuelve el intento y deja el envío disponible ya, con la misma condición que `registrar`.
    async fn soltar(&self, envio: &Envio) -> Result<bool, ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        let ahora = e.reloj;
        let Some(f) = e.filas.iter_mut().find(|f| {
            f.id == envio.id() && f.estado == EstadoEnvio::Pendiente && f.intentos == envio.intentos()
        }) else {
            return Ok(false);
        };
        f.intentos -= 1;
        f.proximo = ahora;
        Ok(true)
    }
}

/// El envío tal como lo ve el trabajador.
fn to_envio(f: &Fila) -> Envio {
    Envio::cargar(
        f.id,
        f.empresa,
        f.intentos,
        &DatosEnvio {
            clave: f.contenido.clave().como_texto(),
            correo: f.contenido.correo().como_texto(),
            nombre: f.contenido.nombre().como_texto(),
            asunto: f.contenido.asunto().como_texto(),
            cuerpo: f.contenido.cuerpo().como_texto(),
        },
    )
    .unwrap()
}

/// Servidor de correo de mentira: responde lo que se le programó, en orden, y anota a quién le mandaron.
#[derive(Default, Clone)]
pub struct CorreoDeMentira {
    respuestas: Arc<Mutex<VecDeque<Result<(), FalloEnvio>>>>,
    enviados: Arc<Mutex<Vec<Uuid>>>,
}

impl CorreoDeMentira {
    /// Un servidor que acepta todo.
    pub fn que_acepta() -> Self {
        Self::default()
    }

    /// Un servidor que da estas respuestas, una por envío; cuando se acaban, acepta.
    pub fn que_responde(respuestas: impl IntoIterator<Item = Result<(), FalloEnvio>>) -> Self {
        let c = Self::default();
        c.respuestas.lock().unwrap().extend(respuestas);
        c
    }

    /// Los ids de los envíos que se le pidieron mandar, en orden.
    pub fn pedidos(&self) -> Vec<Uuid> {
        self.enviados.lock().unwrap().clone()
    }
}

impl EnviarCorreo for CorreoDeMentira {
    /// Anota el pedido y devuelve la siguiente respuesta programada (o `Ok`).
    async fn enviar(&self, envio: &Envio) -> Result<(), FalloEnvio> {
        self.enviados.lock().unwrap().push(envio.id().valor());
        self.respuestas.lock().unwrap().pop_front().unwrap_or(Ok(()))
    }
}
