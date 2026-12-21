//! El tope de pedidos del receptor (pregunta 11, R27), en memoria y sin crates: pedidos a la vez por campaña y pedidos por
//! campaña y por minuto. Se reinicia al reiniciar y no se comparte entre instancias (plan §4.4, fila 22). Un parcial y un completo
//! cuentan cada uno: 60 personas por minuto son 120 pedidos.

use kernel::CampanaId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// Los números del tope (de `config`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfigTope {
    pub a_la_vez: u32,
    pub por_minuto: u32,
}

impl Default for ConfigTope {
    fn default() -> Self {
        Self {
            a_la_vez: 5,
            por_minuto: 120,
        }
    }
}

/// Cuántas campañas se recuerdan antes de olvidar las de minutos pasados (acota la memoria).
const MAX_CAMPANAS: usize = 10_000;

#[derive(Default)]
struct Cuentas {
    a_la_vez: HashMap<CampanaId, u32>,
    por_minuto: HashMap<CampanaId, (u64, u32)>,
}

/// El tope compartido por todos los pedidos del servicio.
#[derive(Clone, Default)]
pub struct TopeDeRegistros {
    config: ConfigTope,
    cuentas: Arc<Mutex<Cuentas>>,
}

/// Un pedido dentro del tope: al soltarse libera su lugar «a la vez».
pub struct Turno {
    campana: CampanaId,
    cuentas: Arc<Mutex<Cuentas>>,
}

impl Drop for Turno {
    fn drop(&mut self) {
        let mut c = self.cuentas.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(n) = c.a_la_vez.get_mut(&self.campana) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                c.a_la_vez.remove(&self.campana);
            }
        }
    }
}

impl TopeDeRegistros {
    pub fn nuevo(config: ConfigTope) -> Self {
        Self {
            config,
            cuentas: Arc::default(),
        }
    }

    /// El minuto de ahora (segundos de la época / 60) y los segundos que le faltan.
    fn minuto() -> (u64, u64) {
        let s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        (s / 60, 60 - s % 60)
    }

    /// Entra un pedido de la campaña o devuelve en cuántos segundos reintentar (`Retry-After`).
    pub fn entrar(&self, campana: CampanaId) -> Result<Turno, u64> {
        let (minuto, faltan) = Self::minuto();
        let mut c = self.cuentas.lock().unwrap_or_else(PoisonError::into_inner);
        if c.por_minuto.len() > MAX_CAMPANAS {
            c.por_minuto.retain(|_, (m, _)| *m == minuto);
        }
        let ahora = c.a_la_vez.get(&campana).copied().unwrap_or(0);
        if ahora >= self.config.a_la_vez {
            return Err(1);
        }
        let entrada = c.por_minuto.entry(campana).or_insert((minuto, 0));
        if entrada.0 != minuto {
            *entrada = (minuto, 0);
        }
        if entrada.1 >= self.config.por_minuto {
            return Err(faltan);
        }
        entrada.1 += 1;
        *c.a_la_vez.entry(campana).or_insert(0) += 1;
        Ok(Turno {
            campana,
            cuentas: Arc::clone(&self.cuentas),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn el_tope_por_minuto_y_a_la_vez_cortan_y_soltar_libera() {
        // Aceptación: 024-A28
        let t = TopeDeRegistros::nuevo(ConfigTope {
            a_la_vez: 2,
            por_minuto: 3,
        });
        let c = CampanaId::desde(Uuid::now_v7());
        let a = t.entrar(c).unwrap();
        let b = t.entrar(c).unwrap();
        assert_eq!(t.entrar(c).err(), Some(1), "dos a la vez");
        drop(a);
        drop(b);
        // El tercero del minuto pasa y el cuarto no (salvo que justo cambie el minuto: entonces vuelve a contar).
        let _ = t.entrar(c).unwrap();
        if let Err(espera) = t.entrar(c) {
            assert!((1..=60).contains(&espera));
        }
        let otra = CampanaId::desde(Uuid::now_v7());
        assert!(t.entrar(otra).is_ok(), "cada campaña tiene su tope");
    }
}
