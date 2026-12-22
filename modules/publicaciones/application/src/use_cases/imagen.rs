//! Ver la imagen de una lámina antes de aprobarla (CRM-Frontend #50). Es una consulta: comprueba `publicaciones:ver` y las marcas que ve
//! la persona, como las demás de [`super::consultas`], y no escribe nada. Implementa [`ConsultaImagen`].

use super::consultas::para_leer;
use super::marcas_del_actor::marcas_del_actor;
use crate::ports::inbound::{ConsultaImagen, ErrorConsultas};
use crate::ports::outbound::{
    EstadoDeEmpresa, ImagenLeida, LeerArchivoDeLamina, LeerImagen, LeerMarcasVisibles, PublicacionId,
};
use kernel::{Actor, EmpresaId};

/// La consulta, genérica sobre la lectura, la empresa, las marcas visibles y dónde están los bytes (DIP).
pub struct ServicioImagenes<L, E, V, A> {
    lectura: L,
    empresas: E,
    visibles: V,
    archivos: A,
}

impl<L, E, V, A> ServicioImagenes<L, E, V, A> {
    /// Arma la consulta con sus cuatro puertos.
    pub fn nuevo(lectura: L, empresas: E, visibles: V, archivos: A) -> Self {
        Self {
            lectura,
            empresas,
            visibles,
            archivos,
        }
    }
}

impl<L, E, V, A> ConsultaImagen for ServicioImagenes<L, E, V, A>
where
    L: LeerArchivoDeLamina,
    E: EstadoDeEmpresa,
    V: LeerMarcasVisibles,
    A: LeerImagen,
{
    /// Primero el permiso y las marcas; después, qué archivo es y sus bytes. Lo que falte en el camino es «no existe», sin decir qué.
    async fn imagen(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        orden: u16,
    ) -> Result<ImagenLeida, ErrorConsultas> {
        para_leer(&self.empresas, actor, empresa).await?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        let archivo = self
            .lectura
            .archivo_de_lamina(empresa, publicacion, orden, &marcas)
            .await?
            .ok_or(ErrorConsultas::ImagenNoExiste)?;
        self.archivos
            .leer(empresa, archivo)
            .await?
            .ok_or(ErrorConsultas::ImagenNoExiste)
    }
}
