//! Lectura de rutas y de trabajos (CQRS, `arquitectura.md` §8): consultas SQL directas que devuelven vistas, sin entidades del
//! dominio. Implementa los puertos `LeerRutas` (une cada ruta con su conexión; lo usa `EjecutorIa`) y `LeerTrabajos` (mira un
//! trabajo de la cola; lo usa `ServicioConsultasTrabajos`).

use ia_api::{EstadoDeTrabajo, MotivoFallo, Tarea, TrabajoId, VistaTrabajo};
use ia_application::{ConexionVista, LeerRutas, LeerTrabajos, RutaVista};
use ia_domain::{ConexionId, EstadoConexion, EstadoTrabajo, Metodo, Orden, Proveedor, TareaIa};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Las rutas de una tarea que valen para una marca o para toda la empresa, con su conexión.
const SQL_RUTAS: &str = "SELECT r.tarea, r.marca_id, r.orden, r.modelo,
        c.id AS conexion_id, c.proveedor, c.metodo, c.estado, c.cupo_vuelve_en, c.secreto_ref
    FROM ia.ia_rutas r
    JOIN ia.conexiones_ia c ON c.empresa_id = r.empresa_id AND c.id = r.conexion_id
    WHERE r.empresa_id = $1 AND r.tarea = $2 AND (r.marca_id IS NULL OR r.marca_id = $3)
    ORDER BY r.orden, r.marca_id NULLS LAST";

/// Un trabajo de la cola, con su entrada (solo para quien lo encoló, ver `VistaTrabajo::entrada`) y sin su resultado.
const SQL_TRABAJO: &str =
    "SELECT tarea, publicacion_id, entrada::text AS entrada, estado, siguiente_intento_en, motivo_fallo, creado_en
    FROM ia.ia_trabajos WHERE para = 'publicacion' AND empresa_id = $1 AND id = $2";

/// Una fila de [`SQL_RUTAS`].
#[derive(FromRow)]
struct FilaRuta {
    tarea: String,
    marca_id: Option<Uuid>,
    orden: i16,
    modelo: String,
    conexion_id: Uuid,
    proveedor: String,
    metodo: String,
    estado: String,
    cupo_vuelve_en: Option<OffsetDateTime>,
    secreto_ref: Option<String>,
}

impl FilaRuta {
    /// Pasa los textos de la base a los valores del dominio. Un valor que el CHECK de la base no permitiría es un dato roto:
    /// error interno que dice la columna, no el contenido.
    fn a_vista(self) -> Result<RutaVista, ErrorAlmacen> {
        let roto =
            |columna: &str| ErrorAlmacen::Interno(format!("ruta de IA con un valor roto en {columna}"));
        Ok(RutaVista {
            tarea: TareaIa::desde_texto(&self.tarea).ok_or_else(|| roto("tarea"))?,
            marca: self.marca_id.map(MarcaId::desde),
            orden: Orden::desde_numero(self.orden).ok_or_else(|| roto("orden"))?,
            modelo: self.modelo,
            conexion: ConexionVista {
                id: ConexionId::desde(self.conexion_id),
                proveedor: Proveedor::desde_texto(&self.proveedor).ok_or_else(|| roto("proveedor"))?,
                metodo: Metodo::desde_texto(&self.metodo).ok_or_else(|| roto("metodo"))?,
                estado: EstadoConexion::desde_texto(&self.estado).ok_or_else(|| roto("estado"))?,
                cupo_vuelve_en: self.cupo_vuelve_en,
                secreto_ref: self.secreto_ref,
            },
        })
    }
}

/// Las consultas de IA en PostgreSQL.
#[derive(Clone)]
pub struct LecturaIaPg {
    pool: PgPool,
}

impl LecturaIaPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl LeerRutas for LecturaIaPg {
    /// Una transacción corta de la empresa (la seguridad por fila ya la limita) con [`SQL_RUTAS`].
    async fn rutas(
        &self,
        empresa: EmpresaId,
        tarea: TareaIa,
        marca: Option<MarcaId>,
    ) -> Result<Vec<RutaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaRuta> = sqlx::query_as(SQL_RUTAS)
            .bind(empresa.valor())
            .bind(tarea.como_texto())
            .bind(marca.map(MarcaId::valor))
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaRuta::a_vista).collect()
    }
}

/// Una fila de [`SQL_TRABAJO`].
#[derive(FromRow)]
struct FilaTrabajo {
    tarea: String,
    publicacion_id: Option<Uuid>,
    entrada: String,
    estado: String,
    siguiente_intento_en: Option<OffsetDateTime>,
    motivo_fallo: Option<String>,
    creado_en: OffsetDateTime,
}

impl FilaTrabajo {
    /// Pasa los textos de la base a la vista pública. Un valor que el CHECK no permitiría es un dato roto: error interno que
    /// dice la columna, no el contenido.
    fn a_vista(self, id: TrabajoId) -> Result<VistaTrabajo, ErrorAlmacen> {
        let roto =
            |columna: &str| ErrorAlmacen::Interno(format!("trabajo de IA con un valor roto en {columna}"));
        let tarea = match TareaIa::desde_texto(&self.tarea) {
            Some(TareaIa::Texto) => Tarea::Texto,
            Some(TareaIa::Imagen) => Tarea::Imagen,
            Some(TareaIa::Analisis) => Tarea::Analisis,
            _ => return Err(roto("tarea")),
        };
        let estado = match EstadoTrabajo::desde_texto(&self.estado).ok_or_else(|| roto("estado"))? {
            EstadoTrabajo::EnCola => EstadoDeTrabajo::EnCola,
            EstadoTrabajo::EnCurso => EstadoDeTrabajo::EnCurso,
            EstadoTrabajo::EsperaCupo => EstadoDeTrabajo::EsperaCupo,
            EstadoTrabajo::Terminado => EstadoDeTrabajo::Terminado,
            EstadoTrabajo::Fallido => EstadoDeTrabajo::Fallido,
            EstadoTrabajo::Cancelado => EstadoDeTrabajo::Cancelado,
        };
        let motivo = match self.motivo_fallo.as_deref() {
            None => None,
            Some("sin_sesion") => Some(MotivoFallo::SinSesion),
            Some("sesion_vencida") => Some(MotivoFallo::SesionVencida),
            Some("limite_plan") => Some(MotivoFallo::LimitePlan),
            Some("modelo_no_disponible") => Some(MotivoFallo::ModeloNoDisponible),
            Some("tiempo") => Some(MotivoFallo::Tiempo),
            Some("otro") => Some(MotivoFallo::Otro),
            Some(_) => return Err(roto("motivo_fallo")),
        };
        Ok(VistaTrabajo {
            id,
            tarea,
            publicacion: self.publicacion_id,
            entrada: self.entrada,
            estado,
            vuelve_en: self.siguiente_intento_en,
            motivo,
            creado_en: self.creado_en,
        })
    }
}

impl LeerTrabajos for LecturaIaPg {
    /// Una transacción corta de la empresa (la seguridad por fila deja ver solo los suyos) con [`SQL_TRABAJO`].
    async fn ver(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
    ) -> Result<Option<VistaTrabajo>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaTrabajo> = sqlx::query_as(SQL_TRABAJO)
            .bind(empresa.valor())
            .bind(trabajo.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(|f| f.a_vista(trabajo)).transpose()
    }
}

impl kernel::ConsultaAuditoria for LecturaIaPg {
    /// La auditoría de este módulo en la empresa, para `GET …/auditoria`, con [`plataforma::auditoria::leer`].
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<kernel::CursorAuditoria>,
        limite: kernel::Limite,
    ) -> Result<Vec<kernel::RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(
            &self.pool,
            plataforma::sql_leer_auditoria!("ia"),
            empresa,
            despues,
            limite,
        )
        .await
    }
}
