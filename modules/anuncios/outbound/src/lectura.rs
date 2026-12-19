//! El lado de leer de anuncios: vistas armadas por SQL con la empresa fijada, sin cargar nada del dominio (arquitectura §8).
//! Implementa [`LeerAnuncios`] y la auditoría de anuncios ([`ConsultaAuditoria`]).

use crate::auditoria::SQL_LEER;
use anuncios_api::{CuentaAnunciosId, PixelLeido, RecursoId};
use anuncios_application::{LeerAnuncios, VistaCuenta, VistaRecurso};
use kernel::{
    ConsultaAuditoria, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, MarcaId, RegistroAuditoria,
};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

const SQL_CUENTAS: &str = "SELECT id, plataforma, nombre, id_externo, estado, pixel_recurso_id
    FROM anuncios.cuentas_anuncios WHERE empresa_id = $1 ORDER BY nombre, id";
const SQL_CUENTA: &str = "SELECT id, plataforma, nombre, id_externo, estado, pixel_recurso_id
    FROM anuncios.cuentas_anuncios WHERE empresa_id = $1 AND id = $2";
const SQL_RECURSOS: &str = "SELECT id, marca_id, tipo, nombre, texto, detalle,
    (tiene_permiso AND (permiso_vence_el IS NULL OR permiso_vence_el>=CURRENT_DATE)) AS tiene_permiso, padre_id, archivo_id IS NOT NULL AS tiene_archivo
    FROM anuncios.recursos WHERE empresa_id = $1 AND marca_id = $2 ORDER BY id DESC LIMIT 500";
const SQL_RECURSO: &str = "SELECT id, marca_id, tipo, nombre, texto, detalle,
    (tiene_permiso AND (permiso_vence_el IS NULL OR permiso_vence_el>=CURRENT_DATE)) AS tiene_permiso, padre_id, archivo_id IS NOT NULL AS tiene_archivo
    FROM anuncios.recursos WHERE empresa_id = $1 AND id = $2";
const SQL_PIXEL: &str = "SELECT id, marca_id, tipo, nombre, texto, detalle,
    (tiene_permiso AND (permiso_vence_el IS NULL OR permiso_vence_el>=CURRENT_DATE)) AS tiene_permiso, padre_id, archivo_id IS NOT NULL AS tiene_archivo
    FROM anuncios.recursos WHERE empresa_id = $1 AND id = $2 AND tipo = 'pixel_meta'";

#[derive(FromRow)]
struct FilaCuenta {
    id: Uuid,
    plataforma: String,
    nombre: String,
    id_externo: String,
    estado: String,
    pixel_recurso_id: Option<Uuid>,
}

impl From<FilaCuenta> for VistaCuenta {
    fn from(f: FilaCuenta) -> Self {
        Self {
            id: CuentaAnunciosId::desde(f.id),
            plataforma: f.plataforma,
            nombre: f.nombre,
            id_externo: f.id_externo,
            estado: f.estado,
            pixel_recurso_id: f.pixel_recurso_id.map(RecursoId::desde),
        }
    }
}

#[derive(FromRow)]
struct FilaRecurso {
    id: Uuid,
    marca_id: Option<Uuid>,
    tipo: String,
    nombre: String,
    texto: Option<String>,
    detalle: Option<String>,
    tiene_permiso: bool,
    padre_id: Option<Uuid>,
    tiene_archivo: bool,
}

impl From<FilaRecurso> for VistaRecurso {
    fn from(f: FilaRecurso) -> Self {
        Self {
            id: RecursoId::desde(f.id),
            marca_id: f.marca_id.map(MarcaId::desde),
            tipo: f.tipo,
            nombre: f.nombre,
            texto: f.texto,
            detalle: f.detalle,
            tiene_permiso: f.tiene_permiso,
            padre_id: f.padre_id.map(RecursoId::desde),
            tiene_archivo: f.tiene_archivo,
        }
    }
}

/// El adaptador de lectura sobre el pool de la app.
#[derive(Clone)]
pub struct LecturaAnunciosPg {
    pub(crate) pool: PgPool,
}

impl LecturaAnunciosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Corre una consulta que devuelve varias filas con la empresa fijada.
    async fn varias<F, T>(
        &self,
        empresa: EmpresaId,
        sql: &'static str,
        id: Option<Uuid>,
    ) -> Result<Vec<T>, ErrorAlmacen>
    where
        F: for<'r> FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
        T: From<F>,
    {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let mut q = sqlx::query_as::<_, F>(sql).bind(empresa.valor());
        if let Some(id) = id {
            q = q.bind(id);
        }
        let filas = q.fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas.into_iter().map(T::from).collect())
    }
}

impl LeerAnuncios for LecturaAnunciosPg {
    async fn cuentas(&self, empresa: EmpresaId) -> Result<Vec<VistaCuenta>, ErrorAlmacen> {
        self.varias::<FilaCuenta, _>(empresa, SQL_CUENTAS, None).await
    }

    async fn cuenta(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
    ) -> Result<Option<VistaCuenta>, ErrorAlmacen> {
        Ok(self
            .varias::<FilaCuenta, VistaCuenta>(empresa, SQL_CUENTA, Some(cuenta.valor()))
            .await?
            .pop())
    }

    async fn recursos(&self, empresa: EmpresaId, marca: MarcaId) -> Result<Vec<VistaRecurso>, ErrorAlmacen> {
        self.varias::<FilaRecurso, _>(empresa, SQL_RECURSOS, Some(marca.valor()))
            .await
    }

    async fn recurso(
        &self,
        empresa: EmpresaId,
        recurso: RecursoId,
    ) -> Result<Option<VistaRecurso>, ErrorAlmacen> {
        Ok(self
            .varias::<FilaRecurso, VistaRecurso>(empresa, SQL_RECURSO, Some(recurso.valor()))
            .await?
            .pop())
    }

    /// Lee la selección y su marca en la misma instantánea, incluso antes de conectar la integración.
    async fn pixel_de_registro(
        &self,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        seleccion: Option<RecursoId>,
    ) -> Result<Option<(RecursoId, Option<MarcaId>)>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
            "SELECT r.id, r.marca_id FROM anuncios.cuentas_anuncios c
             JOIN anuncios.recursos r ON r.empresa_id = c.empresa_id AND r.id = coalesce($3, c.pixel_recurso_id)
             WHERE c.empresa_id = $1 AND c.id = $2 AND r.tipo = 'pixel_meta' AND r.texto IS NOT NULL",
        )
        .bind(empresa.valor())
        .bind(cuenta.valor())
        .bind(seleccion.map(RecursoId::valor))
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|(id, marca)| (RecursoId::desde(id), marca.map(MarcaId::desde))))
    }

    async fn pixel(
        &self,
        empresa: EmpresaId,
        recurso: RecursoId,
    ) -> Result<Option<PixelLeido>, ErrorAlmacen> {
        let fila = self
            .varias::<FilaRecurso, VistaRecurso>(empresa, SQL_PIXEL, Some(recurso.valor()))
            .await?
            .pop();
        Ok(fila.map(|r| PixelLeido {
            id: r.id,
            marca: r.marca_id,
            id_meta: r.texto.unwrap_or_default(),
            nombre: r.detalle,
        }))
    }
}

impl ConsultaAuditoria for LecturaAnunciosPg {
    /// La auditoría de anuncios de la empresa, para `GET …/auditoria`.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}

impl anuncios_api::LeerPonentes for LecturaAnunciosPg {
    /// Revalida empresa, marca, tipo y vigencia al solicitar y al entregar la página.
    async fn autorizados(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        ids: &[Uuid],
    ) -> Result<Vec<anuncios_api::Ponente>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas=sqlx::query_as::<_,(Uuid,String,Option<String>,Option<String>)>(
            "SELECT id,nombre,texto,detalle FROM anuncios.recursos WHERE empresa_id=$1 AND marca_id=$2 AND tipo='ponente'
            AND id=ANY($3) AND tiene_permiso AND (permiso_vence_el IS NULL OR permiso_vence_el>=CURRENT_DATE)
            ORDER BY array_position($3,id)")
            .bind(empresa.valor()).bind(marca.valor()).bind(ids).fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(id, nombre, texto, detalle)| anuncios_api::Ponente {
                id,
                nombre,
                texto,
                detalle,
            })
            .collect())
    }
}

impl anuncios_api::LeerFotos for LecturaAnunciosPg {
    /// La lista de fotos conserva el orden del pedido sin incluir enlaces ni referencias de terceros.
    async fn fotos(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        ids: &[Uuid],
    ) -> Result<Vec<anuncios_api::Foto>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas=sqlx::query_as::<_,(Uuid,Uuid,Option<Uuid>,String)>(
            "SELECT id,archivo_id,padre_id,nombre FROM anuncios.recursos f WHERE empresa_id=$1 AND marca_id=$2
              AND tipo='foto' AND id=ANY($3) AND archivo_id IS NOT NULL AND tiene_permiso
              AND (padre_id IS NULL OR EXISTS (SELECT 1 FROM anuncios.recursos p
                WHERE p.empresa_id=f.empresa_id AND p.marca_id=f.marca_id AND p.id=f.padre_id AND p.tipo='ponente'
                AND p.tiene_permiso AND (p.permiso_vence_el IS NULL OR p.permiso_vence_el>=CURRENT_DATE)))
              AND (permiso_vence_el IS NULL OR permiso_vence_el>=CURRENT_DATE) ORDER BY array_position($3,id)")
            .bind(empresa.valor()).bind(marca.valor()).bind(ids).fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(id, archivo, ponente, nombre)| anuncios_api::Foto {
                id,
                archivo,
                ponente,
                nombre,
            })
            .collect())
    }
}
