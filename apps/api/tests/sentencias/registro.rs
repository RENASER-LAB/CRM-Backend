//! Contador compartido entre la prueba general y los pedidos de una landing.
use std::sync::{Arc, Mutex};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

/// Lo que SQLx dice de cada sentencia: un resumen (las primeras palabras) y, si el resumen no alcanza, el SQL entero.
#[derive(Default)]
struct Campos {
    resumen: String,
    completo: String,
}

impl Visit for Campos {
    /// Guarda los campos de texto del evento de sqlx (la sentencia que se mandó).
    fn record_str(&mut self, campo: &Field, valor: &str) {
        match campo.name() {
            "summary" => self.resumen = valor.to_owned(),
            "db.statement" => self.completo = valor.to_owned(),
            _ => {}
        }
    }
    /// Los demás campos no sirven para contar viajes: se ignoran.
    fn record_debug(&mut self, _: &Field, _: &dyn std::fmt::Debug) {}
}

/// Guarda cada sentencia que ejecuta SQLx, con los espacios y saltos de línea juntados en uno.
#[derive(Clone, Default)]
pub(super) struct Registro(Arc<Mutex<Vec<String>>>);

impl<S: Subscriber> Layer<S> for Registro {
    /// Por cada evento `sqlx::query`, anota la sentencia con [`Campos`].
    fn on_event(&self, evento: &Event<'_>, _: Context<'_, S>) {
        if evento.metadata().target() != "sqlx::query" {
            return;
        }
        let mut c = Campos::default();
        evento.record(&mut c);
        let sql = if c.completo.trim().is_empty() {
            c.resumen
        } else {
            c.completo
        };
        let sql = sql.split_whitespace().collect::<Vec<_>>().join(" ");
        self.0.lock().unwrap().push(sql);
    }
}

impl Registro {
    /// Lo registrado hasta ahora; deja el registro vacío para la próxima medición.
    pub(super) fn tomar(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

/// Viajes a la base de una lista de sentencias: cada una, más el `BEGIN` que SQLx no registra de cada transacción (una
/// transacción empieza siempre con `set_config`, ver [`plataforma::bd::transaccion_de`]).
pub(super) fn viajes(sentencias: &[String]) -> usize {
    sentencias.len()
        + sentencias
            .iter()
            .filter(|s| s.starts_with("SELECT set_config"))
            .count()
}
