//! Las consultas de Studios: comprueban `studios:ver` y las marcas que ve la persona, y leen vistas por los puertos de lectura
//! (CQRS ligero, §8 de `arquitectura.md`). No usan entidades ni puertos de escritura (lo vigila `architecture-tests`).
//! Implementan [`ConsultasStudios`], que usa el adaptador HTTP.

use super::acceso::{exigir, exigir_marca, marcas_del_actor};
use crate::ports::inbound::{ConsultasStudios, ErrorStudios, FiltroProducciones, VideoDescargable};
use crate::ports::outbound::{
    Carpetas, CursorMateriales, CursorProducciones, ErrorRuta, EstadoDeEmpresa, LeerMarca,
    LeerMarcasVisibles, LeerMateriales, LeerPerfiles, LeerProducciones, MaterialVista, PerfilVista,
    ProduccionVista, ResumenProduccion,
};
use kernel::{Actor, EmpresaId, Limite, MarcaId, Pagina, Permiso};
use studios_domain::Estado;
use uuid::Uuid;

/// Las consultas, genéricas sobre sus puertos (DIP): en producción PostgreSQL y el disco; en pruebas, dobles.
pub struct ServicioConsultas<E, K, V, L, M, P, C> {
    empresas: E,
    marcas: K,
    visibles: V,
    producciones: L,
    materiales: M,
    perfiles: P,
    carpetas: C,
}

impl<E, K, V, L, M, P, C> ServicioConsultas<E, K, V, L, M, P, C> {
    /// Arma las consultas con el estado de la empresa, las marcas visibles, las lecturas y las carpetas.
    pub fn nuevo(
        empresas: E,
        marcas: K,
        visibles: V,
        producciones: L,
        materiales: M,
        perfiles: P,
        carpetas: C,
    ) -> Self {
        Self {
            empresas,
            marcas,
            visibles,
            producciones,
            materiales,
            perfiles,
            carpetas,
        }
    }
}

impl<E, K, V, L, M, P, C> ConsultasStudios for ServicioConsultas<E, K, V, L, M, P, C>
where
    E: EstadoDeEmpresa,
    K: LeerMarca,
    V: LeerMarcasVisibles,
    L: LeerProducciones,
    M: LeerMateriales,
    P: LeerPerfiles,
    C: Carpetas,
{
    /// La producción con [`LeerProducciones::ver`], solo si es de una marca visible; si no, `NoExiste`.
    async fn ver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
    ) -> Result<ProduccionVista, ErrorStudios> {
        exigir(&self.empresas, actor, empresa, Permiso::StudiosVer).await?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        self.producciones
            .ver(empresa, id, &marcas)
            .await?
            .ok_or(ErrorStudios::NoExiste)
    }

    /// Una página con [`LeerProducciones::listar`] de las marcas visibles; el cursor es la última fila. Un estado
    /// desconocido es un dato inválido.
    async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        filtro: FiltroProducciones<'_>,
    ) -> Result<Pagina<ResumenProduccion, CursorProducciones>, ErrorStudios> {
        exigir(&self.empresas, actor, empresa, Permiso::StudiosVer).await?;
        if let Some(e) = filtro.estado
            && Estado::desde_texto(e).is_none()
        {
            return Err(ErrorStudios::Invalido {
                campo: "estado",
                motivo: "no es un estado de producción".into(),
            });
        }
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        let filas = self
            .producciones
            .listar(empresa, &marcas, filtro.estado, filtro.despues, filtro.limite)
            .await?;
        Ok(Pagina::desde_filas(
            filas,
            filtro.limite,
            |f: &ResumenProduccion| CursorProducciones {
                creado_en: f.creado_en,
                id: f.id,
            },
        ))
    }

    /// El MP4 de una producción visible: la ruta sale de [`LeerProducciones::ruta_video`] y los bytes de [`Carpetas`].
    async fn video(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
    ) -> Result<VideoDescargable, ErrorStudios> {
        exigir(&self.empresas, actor, empresa, Permiso::StudiosVer).await?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        let ruta = self
            .producciones
            .ruta_video(empresa, id, &marcas)
            .await?
            .ok_or(ErrorStudios::NoExiste)?;
        let bytes = self.carpetas.leer_video(&ruta).await.map_err(|e| match e {
            ErrorRuta::Fuera => ErrorStudios::NoExiste,
            ErrorRuta::DemasiadoGrande => ErrorStudios::NoDisponible(
                "el video existe pero pesa más de 256 MiB y no se sirve por la API: pídelo por la carpeta de salida",
            ),
            ErrorRuta::Almacen(a) => ErrorStudios::Almacen(a),
        })?;
        Ok(VideoDescargable {
            bytes,
            nombre: format!("produccion-{id}.mp4"),
        })
    }

    /// Una página de materiales de las marcas visibles.
    async fn materiales(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        despues: Option<CursorMateriales>,
        limite: Limite,
    ) -> Result<Pagina<MaterialVista, CursorMateriales>, ErrorStudios> {
        exigir(&self.empresas, actor, empresa, Permiso::StudiosVer).await?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        let filas = self.materiales.listar(empresa, &marcas, despues, limite).await?;
        Ok(Pagina::desde_filas(filas, limite, |f: &MaterialVista| {
            CursorMateriales {
                creado_en: f.creado_en,
                id: f.id,
            }
        }))
    }

    /// El perfil de una marca visible, o uno vacío con versión 0; una marca que no se ve es `NoExiste`.
    async fn perfil(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
    ) -> Result<PerfilVista, ErrorStudios> {
        exigir(&self.empresas, actor, empresa, Permiso::StudiosVer).await?;
        let marcas = marcas_del_actor(&self.visibles, actor, empresa).await?;
        exigir_marca(&marcas, marca)?;
        // Quien ve todas las marcas pasa el filtro con cualquier id: una marca que no existe en la empresa (o es de otra) es 404.
        self.marcas
            .marca_activa(empresa, marca)
            .await?
            .ok_or(ErrorStudios::NoExiste)?;
        self.perfiles
            .perfil(empresa, marca, &marcas)
            .await?
            .ok_or(ErrorStudios::NoExiste)
    }
}
