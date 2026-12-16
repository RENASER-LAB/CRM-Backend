//! Puerto de salida de las consultas de marcas: leerlas ya armadas como vistas, sin pasar por la entidad.

use crate::vista::MarcaVista;
use empresas_domain::EstadoMarca;
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId};
use std::future::Future;

/// Leer marcas. Todas reciben la empresa: el almacén solo deja ver las de esa empresa.
pub trait LeerMarcas: Send + Sync {
    /// La marca tal como se muestra, o `None` si no existe en esa empresa.
    fn ver(
        &self,
        empresa: EmpresaId,
        id: MarcaId,
    ) -> impl Future<Output = Result<Option<MarcaVista>, ErrorAlmacen>> + Send;
    /// Hasta `limite + 1` marcas de la empresa ordenadas por id, después de `despues`: la de más indica que hay otra
    /// página.
    fn listar(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMarca>,
        despues: Option<MarcaId>,
        limite: Limite,
    ) -> impl Future<Output = Result<Vec<MarcaVista>, ErrorAlmacen>> + Send;
}
