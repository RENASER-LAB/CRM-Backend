//! El lado de escribir del adaptador de PostgreSQL: la huella con la función `sha256` de la base y el registro del archivo
//! en la transacción de su empresa ([`transaccion_de`]). Implementa [`CalcularHuella`] y [`GuardarRegistro`].

use crate::filas::FilaArchivo;
use archivos_application::ports::outbound::{CalcularHuella, ErrorGuardar, GuardarRegistro, Registrado};
use archivos_domain::{Huella, NuevoArchivo};
use kernel::{EmpresaId, ErrorAlmacen};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea};
use sqlx::PgPool;

/// Nombre de la FK a `empresas.empresas`: si se viola, la empresa no existe.
const FK_EMPRESA: &str = "archivos_empresa";
/// Nombre de la FK a `usuarios.usuarios` (0002): si se viola, `subido_por` no es una persona que exista.
const FK_SUBIDO_POR: &str = "archivos_subido_por";

/// La huella SHA-256 en hexadecimal, calculada por PostgreSQL (`sha256` de `bytea`, funciones binarias de PostgreSQL 18).
/// No hay un crate de hash aprobado y la criptografía no se escribe a mano; la función ya viene con la base que se usa.
const SQL_HUELLA: &str = "SELECT encode(sha256($1), 'hex')";

/// Guarda el registro si el contenido es nuevo; si la huella ya existe en la empresa, no hace nada y devuelve cero filas.
const SQL_REGISTRAR: &str =
    "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella, subido_por)
    VALUES ($1, $2, $3, $4, $5, $6)
    ON CONFLICT ON CONSTRAINT archivos_huella_unica DO NOTHING
    RETURNING id, empresa_id, ruta, tipo_mime, bytes, huella, subido_por";

/// ¿Hay un registro con esa huella en la empresa?
const SQL_HAY_REGISTRO: &str =
    "SELECT EXISTS (SELECT 1 FROM archivos.archivos WHERE empresa_id = $1 AND huella = $2)";

/// El archivo que ya tenía esa huella en la empresa.
const SQL_EXISTENTE: &str = "SELECT id, empresa_id, ruta, tipo_mime, bytes, huella, subido_por
    FROM archivos.archivos WHERE empresa_id = $1 AND huella = $2";

/// Escritura de archivos en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraArchivosPg {
    pool: PgPool,
}

impl EscrituraArchivosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl CalcularHuella for EscrituraArchivosPg {
    /// Manda los bytes a PostgreSQL con [`SQL_HUELLA`] y vuelve a validar el resultado con [`Huella::desde_texto`]. No toca
    /// ninguna tabla, así que no necesita empresa. Es una consulta corta y aparte: no mantiene una transacción abierta
    /// (ARCH-06) mientras el servicio escribe los bytes en el almacén.
    async fn huella_de(&self, bytes: &[u8]) -> Result<Huella, ErrorAlmacen> {
        let texto: String = sqlx::query_scalar(SQL_HUELLA)
            .bind(bytes)
            .fetch_one(&self.pool)
            .await
            .map_err(error_almacen)?;
        Huella::desde_texto(&texto).map_err(|e| ErrorAlmacen::Interno(format!("huella de la base: {e}")))
    }
}

impl GuardarRegistro for EscrituraArchivosPg {
    /// En la transacción de su empresa: [`SQL_REGISTRAR`] y, si la huella ya estaba (cero filas), un `SELECT` del archivo
    /// que hay. Con dos pedidos a la vez, la restricción única deja pasar a uno y el otro ve su fila al terminar.
    /// Una empresa que no existe rompe la FK y se dice [`ErrorGuardar::EmpresaNoExiste`]; una persona que no existe, [`ErrorGuardar::PersonaNoExiste`].
    async fn registrar(
        &self,
        empresa: EmpresaId,
        nuevo: &NuevoArchivo,
        huella: &Huella,
        ruta: &str,
    ) -> Result<Registrado, ErrorGuardar> {
        let bytes = i64::try_from(nuevo.bytes())
            .map_err(|_| ErrorAlmacen::Interno("tamaño fuera de rango".into()))?;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let insertado: Option<FilaArchivo> = sqlx::query_as(SQL_REGISTRAR)
            .bind(empresa.valor())
            .bind(ruta)
            .bind(nuevo.tipo().como_texto())
            .bind(bytes)
            .bind(huella.como_texto())
            .bind(nuevo.subido_por())
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                if viola_foranea(&e, FK_EMPRESA) {
                    ErrorGuardar::EmpresaNoExiste
                } else if viola_foranea(&e, FK_SUBIDO_POR) {
                    ErrorGuardar::PersonaNoExiste
                } else {
                    ErrorGuardar::Almacen(error_almacen(e))
                }
            })?;
        let (fila, es_nuevo) = match insertado {
            Some(fila) => (fila, true),
            None => {
                let existente: FilaArchivo = sqlx::query_as(SQL_EXISTENTE)
                    .bind(empresa.valor())
                    .bind(huella.como_texto())
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(error_almacen)?;
                (existente, false)
            }
        };
        tx.commit().await.map_err(error_almacen)?;
        Ok(Registrado {
            archivo: fila.a_archivo()?,
            nuevo: es_nuevo,
        })
    }

    /// Consulta corta con [`SQL_HAY_REGISTRO`] en la transacción de la empresa. La usa el caso de uso tras un guardado
    /// rechazado, para no quitar bytes que otro registro ya usa.
    async fn hay_registro(&self, empresa: EmpresaId, huella: &Huella) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let hay: bool = sqlx::query_scalar(SQL_HAY_REGISTRO)
            .bind(empresa.valor())
            .bind(huella.como_texto())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.rollback().await.map_err(error_almacen)?;
        Ok(hay)
    }
}
