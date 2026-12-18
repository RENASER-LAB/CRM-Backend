//! El producto que se vende (un evento, un curso, un servicio o un contenido digital): su precio, su moneda y su estado. El
//! estado avanza en una sola dirección: borrador → a la venta → cerrado (spec 020, plan §4).

use crate::error::ErrorVentas;
use crate::monto::Monto;
use kernel::{MarcaId, UsuarioId};

/// El nombre más largo de un producto, en caracteres.
pub const MAX_NOMBRE: usize = 200;

/// Qué clase de producto es (`productos.tipo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoProducto {
    Evento,
    Curso,
    Servicio,
    ContenidoDigital,
}

impl TipoProducto {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Evento => "evento",
            Self::Curso => "curso",
            Self::Servicio => "servicio",
            Self::ContenidoDigital => "contenido_digital",
        }
    }

    /// Lee el texto; otro valor es un dato inválido del campo `tipo`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorVentas> {
        [Self::Evento, Self::Curso, Self::Servicio, Self::ContenidoDigital]
            .into_iter()
            .find(|t| t.como_texto() == texto)
            .ok_or_else(|| ErrorVentas::dato("tipo", "debe ser evento, curso, servicio o contenido_digital"))
    }
}

/// En qué punto de su vida está un producto (`productos.estado`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoProducto {
    Borrador,
    ALaVenta,
    Cerrado,
}

impl EstadoProducto {
    /// El texto que se guarda en la base.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Borrador => "borrador",
            Self::ALaVenta => "a_la_venta",
            Self::Cerrado => "cerrado",
        }
    }

    /// Lee el texto; otro valor es un dato inválido del campo `estado`.
    pub fn desde_texto(texto: &str) -> Result<Self, ErrorVentas> {
        [Self::Borrador, Self::ALaVenta, Self::Cerrado]
            .into_iter()
            .find(|e| e.como_texto() == texto)
            .ok_or_else(|| ErrorVentas::dato("estado", "debe ser borrador, a_la_venta o cerrado"))
    }
}

/// Un producto. Sus campos son privados: el estado cambia solo por [`Producto::pasar_a`], el precio por
/// [`Producto::cambiar_precio`] y los demás datos por sus métodos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Producto {
    nombre: String,
    tipo: TipoProducto,
    precio: Monto,
    estado: EstadoProducto,
    marca: MarcaId,
    responsable: Option<UsuarioId>,
}

/// Valida un nombre: sin espacios de más y de 1 a [`MAX_NOMBRE`] caracteres. Lo usan [`Producto::nuevo`] y [`Producto::renombrar`].
fn nombre_valido(nombre: &str) -> Result<String, ErrorVentas> {
    let nombre = nombre.trim();
    if nombre.is_empty() || nombre.chars().count() > MAX_NOMBRE {
        return Err(ErrorVentas::dato(
            "nombre",
            "es obligatorio y de hasta 200 caracteres",
        ));
    }
    Ok(nombre.to_owned())
}

impl Producto {
    /// Arma un producto nuevo, siempre en borrador. La usa el caso de uso de crear producto.
    pub fn nuevo(
        nombre: &str,
        tipo: TipoProducto,
        precio: Monto,
        marca: MarcaId,
        responsable: Option<UsuarioId>,
    ) -> Result<Self, ErrorVentas> {
        Ok(Self {
            nombre: nombre_valido(nombre)?,
            tipo,
            precio,
            estado: EstadoProducto::Borrador,
            marca,
            responsable,
        })
    }

    /// Arma el producto con el estado que ya tenía guardado, para aplicarle un cambio. La usan los repositorios.
    pub fn desde_guardado(
        nombre: String,
        tipo: TipoProducto,
        precio: Monto,
        estado: EstadoProducto,
        marca: MarcaId,
        responsable: Option<UsuarioId>,
    ) -> Self {
        Self {
            nombre,
            tipo,
            precio,
            estado,
            marca,
            responsable,
        }
    }

    /// El nombre.
    pub fn nombre(&self) -> &str {
        &self.nombre
    }

    /// La clase de producto.
    pub const fn tipo(&self) -> TipoProducto {
        self.tipo
    }

    /// El precio de lista (cada pedido copia el precio del día en sus ítems).
    pub const fn precio(&self) -> Monto {
        self.precio
    }

    /// El estado.
    pub const fn estado(&self) -> EstadoProducto {
        self.estado
    }

    /// La marca a la que pertenece.
    pub const fn marca(&self) -> MarcaId {
        self.marca
    }

    /// Quién lo maneja, si alguien.
    pub const fn responsable(&self) -> Option<UsuarioId> {
        self.responsable
    }

    /// Cambia el nombre con las mismas reglas que al crear.
    pub fn renombrar(&mut self, nombre: &str) -> Result<(), ErrorVentas> {
        self.nombre = nombre_valido(nombre)?;
        Ok(())
    }

    /// Cambia el precio; la moneda del producto no cambia (los pedidos viejos quedarían mezclados) y un producto cerrado no se
    /// edita.
    pub fn cambiar_precio(&mut self, precio: Monto) -> Result<(), ErrorVentas> {
        if self.estado == EstadoProducto::Cerrado {
            return Err(ErrorVentas::dato("estado", "un producto cerrado no se edita"));
        }
        self.precio.misma_moneda(precio)?;
        self.precio = precio;
        Ok(())
    }

    /// Cambia quién lo maneja (o lo deja sin responsable).
    pub fn asignar_responsable(&mut self, responsable: Option<UsuarioId>) {
        self.responsable = responsable;
    }

    /// Avanza el estado: de borrador a «a la venta» y de «a la venta» a cerrado. Cualquier otro paso falla.
    pub fn pasar_a(&mut self, nuevo: EstadoProducto) -> Result<(), ErrorVentas> {
        let permitido = matches!(
            (self.estado, nuevo),
            (EstadoProducto::Borrador, EstadoProducto::ALaVenta)
                | (EstadoProducto::ALaVenta, EstadoProducto::Cerrado)
        );
        if !permitido {
            return Err(ErrorVentas::TransicionInvalida {
                de: self.estado.como_texto(),
                a: nuevo.como_texto(),
            });
        }
        self.estado = nuevo;
        Ok(())
    }
}
