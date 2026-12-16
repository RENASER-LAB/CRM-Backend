//! El id de una publicación, con tipo propio para que el compilador no lo confunda con otro uuid.

use uuid::Uuid;

/// Id de una publicación. Lo da quien la crea (el caso de uso, que lo usa también como referencia del trabajo de IA) y la
/// base lo guarda como llave: guardar con el mismo id otra vez no duplica. Lo usan todos los puertos de este módulo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PublicacionId(Uuid);

impl PublicacionId {
    /// Envuelve un `Uuid` que ya existe (el de la ruta HTTP, de la base o el que acaba de generar el caso de uso).
    pub const fn desde(uuid: Uuid) -> Self {
        Self(uuid)
    }

    /// Devuelve el `Uuid` de adentro, para guardarlo o enviarlo.
    pub const fn valor(self) -> Uuid {
        self.0
    }
}

impl std::fmt::Display for PublicacionId {
    /// Muestra el id como texto, igual que el `Uuid`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_id_va_y_vuelve_sin_cambiar() {
        let uuid = Uuid::from_u128(7);
        assert_eq!(PublicacionId::desde(uuid).valor(), uuid);
        assert_eq!(PublicacionId::desde(uuid).to_string(), uuid.to_string());
    }
}
