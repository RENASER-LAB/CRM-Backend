//! El turno de cada conexión: un semáforo de un permiso por conexión, en memoria del proceso. Con la suscripción de ChatGPT
//! va una llamada a la vez por cuenta (ARCH-07: concurrencia acotada). Implementa el puerto `TurnosDeConexion`; lo usa
//! `EjecutorIa` antes de llamar al proveedor.

use ia_application::TurnosDeConexion;
use ia_domain::ConexionId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Un semáforo por conexión. Es barato de clonar: las copias comparten los mismos turnos.
#[derive(Debug, Clone, Default)]
pub struct TurnosEnMemoria {
    semaforos: Arc<Mutex<HashMap<ConexionId, Arc<Semaphore>>>>,
}

impl TurnosEnMemoria {
    /// El semáforo de la conexión; lo crea la primera vez. El mapa solo crece con las conexiones de la base (pocas).
    fn semaforo(&self, conexion: ConexionId) -> Arc<Semaphore> {
        let mut mapa = self.semaforos.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(
            mapa.entry(conexion)
                .or_insert_with(|| Arc::new(Semaphore::new(1))),
        )
    }
}

impl TurnosDeConexion for TurnosEnMemoria {
    /// El permiso del semáforo; `None` solo si el semáforo se cerró, cosa que aquí nunca se hace.
    type Turno = Option<OwnedSemaphorePermit>;

    /// Espera el permiso de la conexión. Si se cancela la espera (se abandona el futuro), no se retiene nada.
    async fn tomar(&self, conexion: ConexionId) -> Self::Turno {
        self.semaforo(conexion).acquire_owned().await.ok()
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::Duration;
    use uuid::Uuid;

    fn id(n: u128) -> ConexionId {
        ConexionId::desde(Uuid::from_u128(n))
    }

    #[tokio::test]
    async fn el_segundo_en_la_misma_conexion_espera_a_que_se_suelte_el_turno() {
        let turnos = TurnosEnMemoria::default();
        let primero = turnos.tomar(id(1)).await;
        let espera = tokio::time::timeout(Duration::from_millis(50), turnos.tomar(id(1))).await;
        assert!(
            espera.is_err(),
            "no debía obtener el turno mientras otro lo tiene"
        );
        drop(primero);
        let ahora = tokio::time::timeout(Duration::from_millis(500), turnos.tomar(id(1))).await;
        assert!(ahora.is_ok());
    }

    #[tokio::test]
    async fn otra_conexion_no_espera_y_cancelar_la_espera_no_retiene_el_turno() {
        let turnos = TurnosEnMemoria::default();
        let _a = turnos.tomar(id(1)).await;
        let b = tokio::time::timeout(Duration::from_millis(50), turnos.tomar(id(2))).await;
        assert!(b.is_ok());
        // Una espera abandonada a mitad no deja el turno tomado.
        let _ = tokio::time::timeout(Duration::from_millis(20), turnos.tomar(id(1))).await;
        drop(_a);
        let c = tokio::time::timeout(Duration::from_millis(500), turnos.tomar(id(1))).await;
        assert!(c.is_ok());
    }
}
