//! Las filas de `publicaciones.*` y su paso a las piezas del dominio, para el lado de escribir y cargar. Un dato roto en la
//! base es un error del almacén que dice el id y el campo, nunca el contenido.

use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use publicaciones_application::ports::outbound::{ArchivoDeLamina, PublicacionCargada, PublicacionId};
use publicaciones_domain::{
    Estado, Formato, Hashtags, Lamina, Laminas, Plataforma, Proporcion, Publicacion, ReglaRed,
    normalizar_hashtags,
};
use sqlx::FromRow;
use uuid::Uuid;

/// Una publicación tal como está en `publicaciones.publicaciones` (sin el origen, el destino ni el código, que el agente no usa).
#[derive(FromRow)]
pub(crate) struct FilaPublicacion {
    pub id: Uuid,
    pub empresa_id: Uuid,
    pub marca_id: Uuid,
    pub autor_id: Uuid,
    pub campana_id: Option<Uuid>,
    pub formato: String,
    pub proporcion: String,
    pub titulo: String,
    pub texto: String,
    pub estado: String,
}

/// Una lámina tal como está en `publicaciones.publicacion_laminas`.
#[derive(FromRow)]
pub(crate) struct FilaLamina {
    pub orden: i16,
    pub archivo_id: Option<Uuid>,
    pub titulo: Option<String>,
}

/// Un error del almacén por un dato que la base guarda pero el dominio no acepta.
fn roto(id: Uuid, campo: &str) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("publicación {id} con un dato roto en {campo}"))
}

/// El orden de una lámina como número del dominio (desde 1, cabe en `u16`).
pub(crate) fn orden_de(id: Uuid, orden: i16) -> Result<u16, ErrorAlmacen> {
    u16::try_from(orden).map_err(|_| roto(id, "orden"))
}

impl FilaPublicacion {
    /// Arma la entidad del dominio con sus láminas y hashtags, y la lista de los archivos ya asignados. Los hashtags se
    /// guardaron ya normalizados: pasarlos otra vez por [`normalizar_hashtags`] los deja igual, y el tope se abre del todo
    /// para no cortar nada al leer.
    pub(crate) fn a_cargada(
        self,
        laminas: Vec<FilaLamina>,
        hashtags: &[String],
    ) -> Result<PublicacionCargada, ErrorAlmacen> {
        let id = self.id;
        let mut archivos = Vec::new();
        let mut del_dominio = Vec::with_capacity(laminas.len());
        for fila in laminas {
            let orden = orden_de(id, fila.orden)?;
            let lamina = Lamina::nueva(orden, fila.titulo.as_deref()).map_err(|_| roto(id, "lámina"))?;
            del_dominio.push(match fila.archivo_id {
                Some(archivo) => {
                    archivos.push(ArchivoDeLamina { orden, archivo });
                    lamina.con_archivo()
                }
                None => lamina,
            });
        }
        let laminas = Laminas::nuevas(del_dominio).map_err(|_| roto(id, "láminas"))?;
        let sin_tope =
            ReglaRed::nueva(Plataforma::Instagram, usize::MAX, 1).map_err(|_| roto(id, "hashtags"))?;
        let hashtags: Hashtags = normalizar_hashtags(None, hashtags, &sin_tope);
        let publicacion = Publicacion::reconstruir(
            Formato::desde_texto(&self.formato).map_err(|_| roto(id, "formato"))?,
            Proporcion::desde_texto(&self.proporcion).map_err(|_| roto(id, "proporcion"))?,
            self.titulo,
            self.texto,
            hashtags,
            laminas,
            Estado::desde_texto(&self.estado).map_err(|_| roto(id, "estado"))?,
        );
        Ok(PublicacionCargada {
            id: PublicacionId::desde(id),
            empresa: EmpresaId::desde(self.empresa_id),
            marca: MarcaId::desde(self.marca_id),
            autor: self.autor_id,
            campana: self.campana_id,
            publicacion,
            archivos,
        })
    }
}
