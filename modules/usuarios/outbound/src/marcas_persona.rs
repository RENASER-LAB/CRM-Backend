//! Lado de los comandos de las marcas de una persona (spec 019): reemplaza el conjunto de marcas asignadas en PostgreSQL,
//! con seguridad por fila, y anota `asignar_marcas` en `usuarios.auditoria` en la MISMA transacción (013-R9). Implementa
//! [`GuardarMarcasDePersona`] sobre [`EscrituraUsuariosPg`], como `escritura.rs` hace con las membresías; lo que lee está
//! en `lectura.rs`.

use crate::auditoria;
use crate::escritura::EscrituraUsuariosPg;
use kernel::{Autor, EmpresaId, MarcaId, UsuarioId};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea};
use usuarios_application::ports::outbound::{ErrorGuardar, GuardarMarcasDePersona};
use uuid::Uuid;

/// Lo que devuelve la sentencia de reemplazar: las marcas que tenía antes la persona.
type MarcasDeAntes = (Vec<Uuid>,);

impl GuardarMarcasDePersona for EscrituraUsuariosPg {
    /// En una transacción fijada a la empresa: bloquea la fila de la membresía (`FOR NO KEY UPDATE`: dos `PUT` a la vez
    /// de la misma persona se ordenan y el segundo ve lo que dejó el primero) y, en una sola sentencia, lee las marcas de
    /// antes, borra las que sobran y agrega las que faltan (`ON CONFLICT DO NOTHING`). La base rechaza una marca de otra
    /// empresa con la clave foránea compuesta (`membresia_marcas_marca`). Con las de antes y las pedidas arma la
    /// auditoría ([`auditoria::al_asignar_marcas`]); si el conjunto no cambió, no anota. `marcas` llega sin repetir y
    /// ordenada (`marcas_pedidas` del dominio).
    async fn reemplazar_marcas(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        marcas: &[MarcaId],
    ) -> Result<Vec<MarcaId>, ErrorGuardar> {
        let ids: Vec<Uuid> = marcas.iter().map(|m| m.valor()).collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let membresia: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM usuarios.membresias WHERE empresa_id = $1 AND usuario_id = $2 FOR NO KEY UPDATE",
        )
        .bind(empresa.valor())
        .bind(usuario.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let membresia = membresia.ok_or(ErrorGuardar::NoExiste)?;
        let antes: Option<MarcasDeAntes> = sqlx::query_as(
            "WITH antes AS (
                 SELECT marca_id FROM usuarios.membresia_marcas WHERE empresa_id = $1 AND membresia_id = $2),
             quitadas AS (
                 DELETE FROM usuarios.membresia_marcas
                 WHERE empresa_id = $1 AND membresia_id = $2 AND marca_id <> ALL($3::uuid[])),
             puestas AS (
                 INSERT INTO usuarios.membresia_marcas (empresa_id, membresia_id, marca_id, asignada_por)
                 SELECT $1, $2, marca, $4 FROM unnest($3::uuid[]) AS marca
                 ON CONFLICT DO NOTHING)
             SELECT ARRAY(SELECT marca_id FROM antes ORDER BY 1)",
        )
        .bind(empresa.valor())
        .bind(membresia)
        .bind(&ids)
        .bind(autor.usuario().map(UsuarioId::valor))
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            if viola_foranea(&e, "membresia_marcas_marca") {
                ErrorGuardar::MarcaNoExiste
            } else {
                ErrorGuardar::Almacen(error_almacen(e))
            }
        })?;
        let (antes,) = antes.unwrap_or_default();
        let antes: Vec<MarcaId> = antes.into_iter().map(MarcaId::desde).collect();
        if let Some(evento) = auditoria::al_asignar_marcas(autor, empresa, usuario, &antes, marcas)? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(marcas.to_vec())
    }
}
