//! El lado de escribir del adaptador de PostgreSQL: guardar la publicación nueva con sus láminas y hashtags, ponerle la
//! imagen a una lámina y dejarla por aprobar. Cada operación es una transacción corta fijada a su empresa
//! ([`transaccion_de`]); nunca espera a la IA con una abierta (ARCH-06). Implementa [`GuardarPublicacion`],
//! [`GuardarArchivoDeLamina`] y [`DejarPorAprobar`]; cargar está en `carga.rs`. Si el que llama pasa [`DatosAuditoria`], la fila
//! de auditoría (`auditoria.rs`) se guarda en la misma transacción.

use crate::auditoria::anotar;
use crate::carga::cargar_en;
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea};
use publicaciones_application::ports::outbound::{
    DatosAuditoria, DejarPorAprobar, ErrorEnviarAprobacion, ErrorGuardarLamina, ErrorGuardarPublicacion,
    GuardarArchivoDeLamina, GuardarPublicacion, PublicacionId, PublicacionNueva,
};
use publicaciones_domain::Estado;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Nombres de las restricciones de la migración 0001, para decir qué faltó.
const FK_EMPRESA: &str = "publicaciones_empresa";
const FK_MARCA: &str = "publicaciones_marca";
const FK_ARCHIVO: &str = "publicacion_laminas_archivo";

/// Origen y destino de lo que crea el agente: la IA lo genera y todavía no sale a ninguna parte.
const ORIGEN_IA: &str = "ia";
const DESTINO_NINGUNO: &str = "ninguno";

/// Crea la publicación en borrador; si el id ya existe, no hace nada y devuelve cero filas.
const SQL_PUBLICACION: &str = "INSERT INTO publicaciones.publicaciones
    (id, empresa_id, marca_id, autor_id, campana_id, formato, origen, proporcion, titulo, texto, destino, estado)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
    ON CONFLICT ON CONSTRAINT publicaciones_pk DO NOTHING";

/// Las láminas nuevas, todas juntas y sin imagen.
const SQL_LAMINAS: &str =
    "INSERT INTO publicaciones.publicacion_laminas (empresa_id, publicacion_id, orden, titulo)
    SELECT $1, $2, orden, titulo FROM UNNEST($3::smallint[], $4::text[]) AS l (orden, titulo)";

/// Los hashtags nuevos, todos juntos y con su orden.
const SQL_HASHTAGS: &str =
    "INSERT INTO publicaciones.publicacion_hashtags (empresa_id, publicacion_id, hashtag, orden)
    SELECT $1, $2, hashtag, orden FROM UNNEST($3::text[], $4::smallint[]) AS h (hashtag, orden)";

/// Los avisos nuevos, todos juntos y con su posición; repetir la entrega no los duplica.
const SQL_AVISOS: &str = "INSERT INTO publicaciones.publicacion_avisos
    (empresa_id, publicacion_id, orden, lamina_orden, codigo, mensaje)
    SELECT $1, $2, orden, lamina, codigo, mensaje
    FROM UNNEST($3::smallint[], $4::smallint[], $5::text[], $6::text[]) AS a (orden, lamina, codigo, mensaje)
    ON CONFLICT ON CONSTRAINT publicacion_avisos_pk DO NOTHING";

/// El estado de la publicación, con la fila bloqueada hasta el final de la transacción.
const SQL_ESTADO: &str = "SELECT estado FROM publicaciones.publicaciones
    WHERE empresa_id = $1 AND id = $2 FOR UPDATE";

/// La imagen de la lámina.
const SQL_ARCHIVO: &str = "UPDATE publicaciones.publicacion_laminas SET archivo_id = $4
    WHERE empresa_id = $1 AND publicacion_id = $2 AND orden = $3";

/// El nuevo estado, solo si en la base seguía en borrador.
/// Guarda también cuándo quedó por aprobar: es la `enviada_en` de la revisión de Coordinación (spec 023).
const SQL_POR_APROBAR: &str =
    "UPDATE publicaciones.publicaciones SET estado = $3, enviada_a_aprobar_en = now()
    WHERE empresa_id = $1 AND id = $2 AND estado = 'borrador'";

/// Escritura de publicaciones en PostgreSQL. También carga la entidad (`carga.rs`).
#[derive(Clone)]
pub struct EscrituraPublicacionesPg {
    pool: PgPool,
}

impl EscrituraPublicacionesPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// El pool, para `carga.rs`.
    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }
}

/// Un número que debe caber en `smallint`: el orden de una lámina o de un hashtag.
fn a_smallint(valor: usize) -> Result<i16, ErrorAlmacen> {
    i16::try_from(valor).map_err(|_| ErrorAlmacen::Interno("orden fuera de rango".into()))
}

impl GuardarPublicacion for EscrituraPublicacionesPg {
    /// En la transacción de la empresa: [`SQL_PUBLICACION`] y, solo si la creó, sus láminas y hashtags con
    /// [`SQL_LAMINAS`] y [`SQL_HASHTAGS`]. Rechaza antes de tocar la base lo que no es un borrador sin imágenes. Una marca o
    /// empresa que no existen rompen su llave foránea y se dicen como tales.
    async fn guardar(&self, nueva: &PublicacionNueva) -> Result<bool, ErrorGuardarPublicacion> {
        let p = &nueva.publicacion;
        if p.estado() != Estado::Borrador {
            return Err(ErrorGuardarPublicacion::SoloBorrador);
        }
        if p.laminas().iter().any(|l| l.tiene_archivo()) {
            return Err(ErrorGuardarPublicacion::LaminasConImagen);
        }
        let ordenes = (p.laminas().iter())
            .map(|l| {
                i16::try_from(l.orden()).map_err(|_| ErrorAlmacen::Interno("orden fuera de rango".into()))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let titulos: Vec<Option<String>> = p
            .laminas()
            .iter()
            .map(|l| l.titulo().map(str::to_owned))
            .collect();
        let tags: Vec<String> = p.hashtags().iter().map(|h| h.como_texto().to_owned()).collect();
        let ordenes_tags = (1..=tags.len()).map(a_smallint).collect::<Result<Vec<_>, _>>()?;

        let mut tx = transaccion_de(&self.pool, nueva.empresa).await?;
        let insertada = sqlx::query(SQL_PUBLICACION)
            .bind(nueva.id.valor())
            .bind(nueva.empresa.valor())
            .bind(nueva.marca.valor())
            .bind(nueva.autor)
            .bind(nueva.campana)
            .bind(p.formato().como_texto())
            .bind(ORIGEN_IA)
            .bind(p.proporcion().como_texto())
            .bind(p.titulo())
            .bind(p.texto())
            .bind(DESTINO_NINGUNO)
            .bind(p.estado().como_texto())
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                if viola_foranea(&e, FK_EMPRESA) {
                    ErrorGuardarPublicacion::EmpresaNoExiste
                } else if viola_foranea(&e, FK_MARCA) {
                    ErrorGuardarPublicacion::MarcaNoExiste
                } else {
                    ErrorGuardarPublicacion::Almacen(error_almacen(e))
                }
            })?;
        if insertada.rows_affected() == 0 {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(false);
        }
        sqlx::query(SQL_LAMINAS)
            .bind(nueva.empresa.valor())
            .bind(nueva.id.valor())
            .bind(&ordenes)
            .bind(&titulos)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if !tags.is_empty() {
            sqlx::query(SQL_HASHTAGS)
                .bind(nueva.empresa.valor())
                .bind(nueva.id.valor())
                .bind(&tags)
                .bind(&ordenes_tags)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        if !nueva.avisos.is_empty() {
            let posiciones = (1..=nueva.avisos.len())
                .map(a_smallint)
                .collect::<Result<Vec<_>, _>>()?;
            let laminas = nueva
                .avisos
                .iter()
                .map(|a| a.lamina.map(i16::try_from).transpose())
                .collect::<Result<Vec<Option<i16>>, _>>()
                .map_err(|_| ErrorAlmacen::Interno("orden de lámina fuera de rango".into()))?;
            let codigos: Vec<&str> = nueva.avisos.iter().map(|a| a.codigo.as_str()).collect();
            let mensajes: Vec<&str> = nueva.avisos.iter().map(|a| a.mensaje.as_str()).collect();
            sqlx::query(SQL_AVISOS)
                .bind(nueva.empresa.valor())
                .bind(nueva.id.valor())
                .bind(&posiciones)
                .bind(&laminas)
                .bind(&codigos)
                .bind(&mensajes)
                .execute(&mut *tx)
                .await
                .map_err(error_almacen)?;
        }
        if let Some(datos) = &nueva.auditoria {
            let despues = json!({
                "formato": p.formato().como_texto(),
                "estado": p.estado().como_texto(),
                "laminas": ordenes.len(),
                "hashtags": tags.len(),
                "avisos": nueva.avisos.len(),
            });
            let cambios = json!({ "antes": null, "despues": despues });
            anotar(&mut tx, nueva.empresa, datos, nueva.id.valor(), cambios).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }
}

impl GuardarArchivoDeLamina for EscrituraPublicacionesPg {
    /// Bloquea la fila de la publicación ([`SQL_ESTADO`]), comprueba que siga en borrador y cambia la imagen de la lámina
    /// con [`SQL_ARCHIVO`]. Un archivo que no existe en la empresa rompe la llave `publicacion_laminas_archivo`.
    async fn asignar(
        &self,
        empresa: EmpresaId,
        publicacion: PublicacionId,
        orden: u16,
        archivo: Uuid,
        auditoria: Option<&DatosAuditoria>,
    ) -> Result<(), ErrorGuardarLamina> {
        let orden = i16::try_from(orden).map_err(|_| ErrorGuardarLamina::NoExiste)?;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let estado: Option<String> = sqlx::query_scalar(SQL_ESTADO)
            .bind(empresa.valor())
            .bind(publicacion.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        match estado.as_deref() {
            None => return Err(ErrorGuardarLamina::NoExiste),
            Some(e) if e != Estado::Borrador.como_texto() => return Err(ErrorGuardarLamina::NoEsBorrador),
            Some(_) => {}
        }
        let cambiadas = sqlx::query(SQL_ARCHIVO)
            .bind(empresa.valor())
            .bind(publicacion.valor())
            .bind(orden)
            .bind(archivo)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                if viola_foranea(&e, FK_ARCHIVO) {
                    ErrorGuardarLamina::ArchivoNoExiste
                } else {
                    ErrorGuardarLamina::Almacen(error_almacen(e))
                }
            })?
            .rows_affected();
        if cambiadas == 0 {
            return Err(ErrorGuardarLamina::NoExiste);
        }
        if let Some(datos) = auditoria {
            let cambios = json!({ "despues": { "orden": orden, "archivo_id": archivo } });
            anotar(&mut tx, empresa, datos, publicacion.valor(), cambios).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}

impl DejarPorAprobar for EscrituraPublicacionesPg {
    /// Carga la publicación con la fila bloqueada ([`cargar_en`]), deja que el dominio decida
    /// ([`publicaciones_domain::Publicacion::enviar_a_aprobacion`]) y guarda el estado con [`SQL_POR_APROBAR`], que solo
    /// cambia si seguía en borrador.
    async fn dejar_por_aprobar(
        &self,
        empresa: EmpresaId,
        id: PublicacionId,
        auditoria: Option<&DatosAuditoria>,
    ) -> Result<(), ErrorEnviarAprobacion> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cargada = cargar_en(&mut tx, empresa, id, true)
            .await?
            .ok_or(ErrorEnviarAprobacion::NoExiste)?;
        let enviada = cargada.publicacion.clone().enviar_a_aprobacion()?;
        let cambiadas = sqlx::query(SQL_POR_APROBAR)
            .bind(empresa.valor())
            .bind(id.valor())
            .bind(enviada.estado().como_texto())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?
            .rows_affected();
        if cambiadas == 0 {
            return Err(ErrorEnviarAprobacion::Cambiada);
        }
        if let Some(datos) = auditoria {
            let cambios = json!({
                "antes": { "estado": cargada.publicacion.estado().como_texto() },
                "despues": { "estado": enviada.estado().como_texto() },
            });
            anotar(&mut tx, empresa, datos, id.valor(), cambios).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
