//! Lado de los comandos del adaptador de marcas: escribe en PostgreSQL (esquema `empresas`) con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa ([`transaccion_de`]): la política solo deja ver y escribir
//! esa empresa. Cada cambio deja su fila de `empresas.auditoria` en la misma transacción. Implementa [`GuardarMarca`] y [`CargarMarca`]; lo que solo lee está en `lectura.rs`.

use super::auditoria::{CambioMarca, al_crear};
use super::filas::{FilaMarca, columnas_marca, con_antes_marca, leer_en, leer_marca};
use crate::auditoria::anotar;
use empresas_application::ports::outbound::{CargarMarca, ErrorGuardarMarca, GuardarMarca};
use empresas_domain::{
    CambiosMarca, ColorMarca, EstadoMarca, HashtagMarca, Marca, Nombre, NombreCorto, NuevaMarca,
    PlantillaRender,
};
use kernel::{Autor, EmpresaId, ErrorAlmacen, MarcaId, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;

/// Escritura de marcas en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraMarcasPg {
    pool: PgPool,
}

impl EscrituraMarcasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce el error de escribir por el nombre de su restricción: nombre repetido en la empresa o empresa inexistente;
/// lo demás, con [`error_almacen`].
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardarMarca {
    if viola_unica(&e, "marcas_nombre_unico") {
        ErrorGuardarMarca::NombreRepetido
    } else if viola_foranea(&e, "marcas_empresa") {
        ErrorGuardarMarca::EmpresaNoExiste
    } else {
        ErrorGuardarMarca::Almacen(error_almacen(e))
    }
}

impl GuardarMarca for EscrituraMarcasPg {
    /// Un solo `INSERT … RETURNING` en una transacción fijada a la empresa; la base pone id, estado, versión y fecha. La
    /// política rechaza una fila de otra empresa y la restricción única, un nombre repetido.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevaMarca,
    ) -> Result<Marca, ErrorGuardarMarca> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: FilaMarca = sqlx::query_as(concat!(
            "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color, hashtag, plantilla_render)
             VALUES ($1, $2, $3, $4, $5, $6)
             RETURNING ",
            columnas_marca!()
        ))
        .bind(empresa.valor())
        .bind(n.nombre.como_texto())
        .bind(n.nombre_corto.como_texto())
        .bind(n.color.como_texto())
        .bind(n.hashtag.as_ref().map(HashtagMarca::como_texto))
        .bind(n.plantilla_render.as_ref().map(PlantillaRender::como_texto))
        .fetch_one(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        anotar(&mut tx, &al_crear(autor, &fila)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_marca()?)
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión y la sube. Si no toca filas, lee la marca en la misma transacción
    /// con [`leer_en`] para decir si no existe o si la versión cambió (solo en ese camino hay una segunda sentencia).
    async fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: MarcaId,
        c: &CambiosMarca,
        version: Version,
    ) -> Result<Marca, ErrorGuardarMarca> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<CambioMarca> = sqlx::query_as(concat!(
            "UPDATE empresas.marcas SET
                nombre = COALESCE($3, nombre),
                nombre_corto = COALESCE($4, nombre_corto),
                color = COALESCE($5, color),
                hashtag = CASE WHEN $7 THEN $8 ELSE hashtag END,
                plantilla_render = CASE WHEN $9 THEN $10 ELSE plantilla_render END,
                version = version + 1,
                actualizado_en = now()
             WHERE empresa_id = $1 AND id = $2 AND version = $6
             RETURNING ",
            con_antes_marca!()
        ))
        .bind(empresa.valor())
        .bind(id.valor())
        .bind(c.nombre.as_ref().map(Nombre::como_texto))
        .bind(c.nombre_corto.as_ref().map(NombreCorto::como_texto))
        .bind(c.color.as_ref().map(ColorMarca::como_texto))
        .bind(version.0)
        // $7 dice si el hashtag cambia (también para quitarlo) y $8 es el nuevo, o NULL.
        .bind(c.hashtag.is_some())
        .bind(
            c.hashtag
                .as_ref()
                .and_then(|h| h.as_ref().map(HashtagMarca::como_texto)),
        )
        // $9 dice si la plantilla de render cambia (también para quitarla) y $10 es la nueva, o NULL.
        .bind(c.plantilla_render.is_some())
        .bind(
            c.plantilla_render
                .as_ref()
                .and_then(|p| p.as_ref().map(PlantillaRender::como_texto)),
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let resultado = match fila {
            Some(c) => {
                if let Some(evento) = c.al_editar(autor)? {
                    anotar(&mut tx, &evento).await?;
                }
                Ok(c.ahora.a_marca()?)
            }
            None => match leer_en(&mut tx, empresa, id).await? {
                Some(_) => Err(ErrorGuardarMarca::ConflictoVersion),
                None => Err(ErrorGuardarMarca::NoExiste),
            },
        };
        tx.commit().await.map_err(error_almacen)?;
        resultado
    }

    /// Lleva la marca al estado dado con un solo `UPDATE … RETURNING`, siempre (cambie o no). La versión y la fecha solo
    /// se tocan, y se anota `archivar` o `activar`, si el estado de verdad cambia (`CASE WHEN estado <> $3`; en un `UPDATE`, el lado derecho ve la fila de
    /// antes): dos archivados a la vez suben la versión una sola vez y repetirlo devuelve lo mismo. Sin fila,
    /// [`ErrorGuardarMarca::NoExiste`].
    async fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: MarcaId,
        estado: EstadoMarca,
    ) -> Result<Marca, ErrorGuardarMarca> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<CambioMarca> = sqlx::query_as(concat!(
            "UPDATE empresas.marcas SET
                version = CASE WHEN estado <> $3 THEN version + 1 ELSE version END,
                actualizado_en = CASE WHEN estado <> $3 THEN now() ELSE actualizado_en END,
                estado = $3
             WHERE empresa_id = $1 AND id = $2
             RETURNING ",
            con_antes_marca!()
        ))
        .bind(empresa.valor())
        .bind(id.valor())
        .bind(estado.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let cambio = fila.ok_or(ErrorGuardarMarca::NoExiste)?;
        if let Some(evento) = cambio.al_cambiar_estado(autor)? {
            anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.ahora.a_marca()?)
    }
}

impl CargarMarca for EscrituraMarcasPg {
    /// Lee la fila con [`leer_marca`] y la vuelve a validar como entidad con [`FilaMarca::a_marca`].
    async fn por_id(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<Marca>, ErrorAlmacen> {
        leer_marca(&self.pool, empresa, id)
            .await?
            .map(FilaMarca::a_marca)
            .transpose()
    }
}
