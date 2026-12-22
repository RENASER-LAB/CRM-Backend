//! Lo que publicaciones sabe de otros módulos para decidir una salida: el canal (del módulo de chats, por
//! `conversaciones_api::ConsultaCanales`, P13) y la zona horaria de la empresa (por `empresas_api`). Los implementa
//! `publicaciones-outbound` sin leer tablas ajenas (ARCH-04).

use kernel::{CanalId, EmpresaId, ErrorAlmacen, MarcaId};
use publicaciones_domain::Plataforma;
use std::future::Future;

/// Un canal tal como lo necesita la salida. `red` vacío: no es una red donde se publica (WhatsApp).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanalDeSalida {
    pub id: CanalId,
    /// La marca a la que sirve; vacío si sirve a toda la empresa.
    pub marca: Option<MarcaId>,
    pub red: Option<Plataforma>,
    pub nombre: String,
    /// La cuenta en la red (id de Meta o TikTok): a dónde sale.
    pub cuenta_externa: String,
    pub conectado: bool,
    /// Lo que sale por aquí lo aprueba Coordinación.
    pub requiere_autorizacion: bool,
}

impl CanalDeSalida {
    /// Si sirve a la marca de la pieza: la misma marca o toda la empresa (023-R5).
    pub fn sirve_a(&self, marca: MarcaId) -> bool {
        self.marca.is_none_or(|m| m == marca)
    }
}

/// Leer los canales de la empresa.
pub trait LeerCanales: Send + Sync {
    /// El canal, o `None` si no existe en esa empresa (el de otra tampoco se ve).
    fn canal(
        &self,
        empresa: EmpresaId,
        canal: CanalId,
    ) -> impl Future<Output = Result<Option<CanalDeSalida>, ErrorAlmacen>> + Send;

    /// Todos los de la empresa, por plataforma y nombre.
    fn de_empresa(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<CanalDeSalida>, ErrorAlmacen>> + Send;
}

/// La zona horaria de la empresa (`America/Lima` si no dice otra): en ella se muestran las horas de salida (023-R18).
pub trait ZonaDeEmpresa: Send + Sync {
    /// El nombre IANA de la zona.
    fn zona_horaria(&self, empresa: EmpresaId) -> impl Future<Output = Result<String, ErrorAlmacen>> + Send;
}
