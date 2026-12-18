//! El lado de escribir de anuncios: cuentas y recursos, cada cambio con su fila de auditoría en la MISMA transacción, con la
//! empresa fijada ([`transaccion_de`]). Implementa [`GuardarAnuncios`].

use crate::auditoria::anotar;
use anuncios_api::{CuentaAnunciosId, RecursoId};
use anuncios_application::{CambioCuenta, ErrorGuardar, GuardarAnuncios};
use anuncios_domain::{NuevaCuenta, NuevoRecurso};
use kernel::{Autor, EmpresaId, MarcaId};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const SQL_CREAR_CUENTA: &str = "INSERT INTO anuncios.cuentas_anuncios
        (empresa_id, plataforma, nombre, id_externo, estado, pixel_recurso_id)
    VALUES ($1, $2, $3, $4, 'conectada', $5) RETURNING id";
const SQL_LEER_CUENTA: &str = "SELECT nombre, estado, pixel_recurso_id FROM anuncios.cuentas_anuncios
    WHERE empresa_id = $1 AND id = $2 FOR UPDATE";
const SQL_CAMBIAR_CUENTA: &str =
    "UPDATE anuncios.cuentas_anuncios SET nombre = $3, estado = $4, pixel_recurso_id = $5
    WHERE empresa_id = $1 AND id = $2";
const SQL_CREAR_RECURSO: &str =
    "INSERT INTO anuncios.recursos (empresa_id, marca_id, tipo, nombre, texto, detalle, tiene_permiso)
    VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING id";

/// El adaptador de escritura sobre el pool de la app (`crm_app`).
#[derive(Clone)]
pub struct EscrituraAnunciosPg {
    pub(crate) pool: PgPool,
}

impl EscrituraAnunciosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce un error de la base: una clave única repetida es [`ErrorGuardar::Repetido`] y una foránea rota (marca o Pixel que
/// no son de la empresa), [`ErrorGuardar::NoExiste`].
fn traducir(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "cuentas_anuncios_unica") || viola_unica(&e, "recursos_pixel_unico") {
        ErrorGuardar::Repetido
    } else if viola_foranea(&e, "recursos_marca") || viola_foranea(&e, "cuentas_anuncios_pixel") {
        ErrorGuardar::NoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

impl GuardarAnuncios for EscrituraAnunciosPg {
    /// Inserta la cuenta conectada y anota `registrar` · `cuenta_anuncios` con plataforma y estado (nunca el secreto).
    async fn crear_cuenta(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        c: &NuevaCuenta,
        pixel: Option<RecursoId>,
    ) -> Result<CuentaAnunciosId, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Uuid = sqlx::query_scalar(SQL_CREAR_CUENTA)
            .bind(empresa.valor())
            .bind(c.plataforma.como_texto())
            .bind(&c.nombre)
            .bind(&c.id_externo)
            .bind(pixel.map(RecursoId::valor))
            .fetch_one(&mut *tx)
            .await
            .map_err(traducir)?;
        let despues = json!({"plataforma": c.plataforma.como_texto(), "estado": "conectada", "pixel_recurso_id": pixel.map(RecursoId::valor)});
        anotar(
            &mut tx,
            autor,
            empresa,
            "registrar",
            ("cuenta_anuncios", id),
            serde_json::Value::Null,
            despues,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(CuentaAnunciosId::desde(id))
    }

    /// Bloquea la fila, aplica lo que cambia y anota `cambiar_estado` · `cuenta_anuncios` con lo de antes y lo de después.
    async fn cambiar_cuenta(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        cuenta: CuentaAnunciosId,
        cambio: &CambioCuenta,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(String, String, Option<Uuid>)> = sqlx::query_as(SQL_LEER_CUENTA)
            .bind(empresa.valor())
            .bind(cuenta.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let (nombre, estado, pixel) = fila.ok_or(ErrorGuardar::NoExiste)?;
        let nuevo_nombre = cambio.nombre.clone().unwrap_or_else(|| nombre.clone());
        let nuevo_estado = match cambio.conectada {
            Some(true) => "conectada".to_owned(),
            Some(false) => "desconectada".to_owned(),
            None => estado.clone(),
        };
        let nuevo_pixel = cambio.pixel.map_or(pixel, |p| p.map(RecursoId::valor));
        sqlx::query(SQL_CAMBIAR_CUENTA)
            .bind(empresa.valor())
            .bind(cuenta.valor())
            .bind(&nuevo_nombre)
            .bind(&nuevo_estado)
            .bind(nuevo_pixel)
            .execute(&mut *tx)
            .await
            .map_err(traducir)?;
        let antes =
            json!({"nombre_cambiado": nombre != nuevo_nombre, "estado": estado, "pixel_recurso_id": pixel});
        let despues = json!({"estado": nuevo_estado, "pixel_recurso_id": nuevo_pixel});
        anotar(
            &mut tx,
            autor,
            empresa,
            "cambiar_estado",
            ("cuenta_anuncios", cuenta.valor()),
            antes,
            despues,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Inserta el recurso de la marca y anota `crear` · `recurso` con su tipo y nombre (sin el texto completo).
    async fn crear_recurso(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        marca: MarcaId,
        r: &NuevoRecurso,
    ) -> Result<RecursoId, ErrorGuardar> {
        let (tipo, nombre, texto, detalle, permiso) = match r {
            NuevoRecurso::Pixel { id_meta, nombre } => (
                "pixel_meta",
                "pixel",
                id_meta.as_str(),
                Some(nombre.as_str()),
                true,
            ),
            NuevoRecurso::Ponente {
                nombre,
                texto,
                aprobado,
            } => ("ponente", nombre.as_str(), texto.as_str(), None, *aprobado),
            NuevoRecurso::Texto {
                nombre,
                texto,
                aprobado,
            } => ("texto", nombre.as_str(), texto.as_str(), None, *aprobado),
        };
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Uuid = sqlx::query_scalar(SQL_CREAR_RECURSO)
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(tipo)
            .bind(nombre)
            .bind(texto)
            .bind(detalle)
            .bind(permiso)
            .fetch_one(&mut *tx)
            .await
            .map_err(traducir)?;
        let despues =
            json!({"tipo": tipo, "nombre": nombre, "marca_id": marca.valor(), "tiene_permiso": permiso});
        anotar(
            &mut tx,
            autor,
            empresa,
            "crear",
            ("recurso", id),
            serde_json::Value::Null,
            despues,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(RecursoId::desde(id))
    }
}
