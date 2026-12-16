//! Lado de los comandos del adaptador de invitaciones: escribe en `usuarios.invitaciones` con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa y deja su fila de `usuarios.auditoria` en la MISMA transacción
//! (013-R9). El token nunca se guarda: PostgreSQL calcula su SHA-256 (`sha256`) y solo eso queda. Implementa
//! [`GuardarInvitacion`] y [`BuscarInvitacion`]; lo que solo lee está en `lectura.rs`.

use super::filas::FilaInvitacion;
use crate::auditoria::anotar;
use crate::escritura::{error_al_guardar, persona_de_correo};
use crate::filas::FilaMiembro;
use kernel::{Actor, Autor, EmpresaId, ErrorAlmacen, UsuarioId};
use plataforma::bd::{error_almacen, transaccion, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{
    AltaInvitacion, BuscarInvitacion, ErrorGuardar, ErrorGuardarInvitacion, GuardarInvitacion,
    InvitacionGuardada,
};
use usuarios_domain::{Invitacion, InvitacionId, Miembro};

/// El hash del token, calculado por PostgreSQL: SHA-256 en hexadecimal, en minúsculas. `$n` es el token en claro.
macro_rules! hash_sql {
    ($n:literal) => {
        concat!("encode(sha256(convert_to(", $n, ", 'UTF8')), 'hex')")
    };
}

/// Escritura de invitaciones en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraInvitacionesPg {
    pool: PgPool,
}

impl EscrituraInvitacionesPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce el error de crear una invitación por el nombre de su restricción.
fn error_al_crear(e: sqlx::Error) -> ErrorGuardarInvitacion {
    if viola_unica(&e, "invitaciones_una_pendiente") {
        ErrorGuardarInvitacion::YaHayPendiente
    } else if viola_foranea(&e, "invitaciones_rol") {
        ErrorGuardarInvitacion::RolNoExiste
    } else {
        ErrorGuardarInvitacion::Almacen(error_almacen(e))
    }
}

/// Traduce el error de escribir la membresía al aceptar.
fn desde_guardar(e: ErrorGuardar) -> ErrorGuardarInvitacion {
    match e {
        ErrorGuardar::YaEsMiembro => ErrorGuardarInvitacion::YaEsMiembro,
        ErrorGuardar::RolNoExiste => ErrorGuardarInvitacion::RolNoExiste,
        ErrorGuardar::Almacen(a) => ErrorGuardarInvitacion::Almacen(a),
        otro => ErrorGuardarInvitacion::Almacen(ErrorAlmacen::Interno(otro.to_string())),
    }
}

/// Cuando un `UPDATE` condicionado no toca ninguna fila: si la invitación no existe en la empresa, es `NoExiste`; si existe
/// pero ya no está pendiente, `NoPendiente`. Es el único camino con una sentencia de más.
async fn por_que_no(
    tx: &mut sqlx::PgConnection,
    empresa: EmpresaId,
    id: InvitacionId,
) -> Result<ErrorGuardarInvitacion, ErrorAlmacen> {
    let hay: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM usuarios.invitaciones WHERE empresa_id = $1 AND id = $2)",
    )
    .bind(empresa.valor())
    .bind(id.valor())
    .fetch_one(tx)
    .await
    .map_err(error_almacen)?;
    Ok(if hay {
        ErrorGuardarInvitacion::NoPendiente
    } else {
        ErrorGuardarInvitacion::NoExiste
    })
}

impl GuardarInvitacion for EscrituraInvitacionesPg {
    /// En una transacción fijada a la empresa: mira que la persona no sea ya miembro, inserta la invitación con el hash del
    /// token y anota `invitar` con [`FilaInvitacion::al_invitar`]. La base rechaza una segunda pendiente del mismo correo y
    /// un rol de otra empresa.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alta: &AltaInvitacion<'_>,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let es_miembro: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM usuarios.membresias m JOIN usuarios.usuarios u ON u.id = m.usuario_id
                            WHERE m.empresa_id = $1 AND u.email = $2)",
        )
        .bind(empresa.valor())
        .bind(alta.nueva.correo.como_texto())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        if es_miembro {
            return Err(ErrorGuardarInvitacion::YaEsMiembro);
        }
        let fila: Option<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(concat!(
            "INSERT INTO usuarios.invitaciones (empresa_id, email, nombre, rol_id, acceso, token_hash, invitado_por, expira_en)
             VALUES ($1, $2, $3, $4, $5, ",
            hash_sql!("$6"),
            ", $7, $8)"
        )))
        .bind(empresa.valor())
        .bind(alta.nueva.correo.como_texto())
        .bind(alta.nueva.nombre.como_texto())
        .bind(alta.rol.valor())
        .bind(alta.nueva.acceso.como_texto())
        .bind(alta.token)
        .bind(alta.invitado_por.map(UsuarioId::valor))
        .bind(alta.expira_en)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_crear)?;
        let fila = fila.ok_or_else(|| ErrorAlmacen::Interno("invitación recién creada no aparece".into()))?;
        anotar(&mut tx, &fila.al_invitar(autor)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_guardada()?)
    }

    /// Un solo `UPDATE … RETURNING` que cambia el hash (el token anterior deja de servir), suma un envío y renueva el plazo,
    /// solo si sigue pendiente. Si no toca filas, [`por_que_no`] dice si no existe o si ya no está pendiente. Anota `reenviar`.
    async fn reenviar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: InvitacionId,
        token: &str,
        expira_en: OffsetDateTime,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(concat!(
            "UPDATE usuarios.invitaciones SET token_hash = ",
            hash_sql!("$3"),
            ", envios = envios + 1, expira_en = $4, actualizado_en = now()
             WHERE empresa_id = $1 AND id = $2 AND estado = 'pendiente'"
        )))
        .bind(empresa.valor())
        .bind(id.valor())
        .bind(token)
        .bind(expira_en)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some(fila) = fila else {
            return Err(por_que_no(&mut tx, empresa, id).await?);
        };
        anotar(&mut tx, &fila.al_reenviar(autor)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_guardada()?)
    }

    /// Un solo `UPDATE … RETURNING` que deja la pendiente anulada (no borra nada); si no toca filas, [`por_que_no`]. Anota
    /// `anular` con el estado de antes y el de ahora.
    async fn anular(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: InvitacionId,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(
            "UPDATE usuarios.invitaciones SET estado = 'anulada', anulada_en = now(), actualizado_en = now()
             WHERE empresa_id = $1 AND id = $2 AND estado = 'pendiente'"
        ))
        .bind(empresa.valor())
        .bind(id.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some(fila) = fila else {
            return Err(por_que_no(&mut tx, empresa, id).await?);
        };
        anotar(&mut tx, &fila.al_cambiar_estado(autor, "anular")?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_guardada()?)
    }

    /// En una transacción fijada a la empresa de la invitación: la pasa a aceptada con un `UPDATE` que exige que SIGA
    /// pendiente y vigente en `ahora` (si dos pedidos compiten, uno solo toca la fila), crea la persona si es nueva
    /// ([`persona_de_correo`]) y su membresía con el rol y el nombre de la invitación, y anota `aceptar` y `agregar` con la
    /// persona como autora. Si la persona ya era miembro, deshace todo.
    async fn aceptar(
        &self,
        invitacion: &Invitacion,
        ahora: OffsetDateTime,
    ) -> Result<Miembro, ErrorGuardarInvitacion> {
        let empresa = invitacion.empresa;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(
            "UPDATE usuarios.invitaciones SET estado = 'aceptada', aceptada_en = $3, actualizado_en = $3
             WHERE empresa_id = $1 AND id = $2 AND estado = 'pendiente' AND expira_en > $3"
        ))
        .bind(empresa.valor())
        .bind(invitacion.id.valor())
        .bind(ahora)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some(fila) = fila else {
            return Err(ErrorGuardarInvitacion::NoPendiente);
        };
        let correo = invitacion.correo.como_texto();
        let nombre = invitacion.nombre.como_texto();
        let persona = persona_de_correo(&mut tx, correo, nombre).await?;
        let miembro: Option<crate::auditoria::FilaCambio> = sqlx::query_as(miembro_escrito_sql!(
            "INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, $4)"
        ))
        .bind(empresa.valor())
        .bind(persona)
        .bind(invitacion.rol.valor())
        .bind(nombre)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| desde_guardar(error_al_guardar(e)))?;
        let miembro =
            miembro.ok_or_else(|| ErrorAlmacen::Interno("membresía recién creada no aparece".into()))?;
        // La persona que acepta es quien actúa: todavía no tiene sesión enlazada, así que el actor se arma con su id.
        let autor = Autor::equipo(&Actor {
            usuario: Some(UsuarioId::desde(persona)),
            admin_plataforma: false,
            membresias: Vec::new(),
        });
        anotar(&mut tx, &fila.al_cambiar_estado(&autor, "aceptar")?).await?;
        anotar(&mut tx, &miembro.al_agregar(&autor, empresa)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        let m: FilaMiembro = miembro.fila;
        Ok(m.a_miembro()?)
    }
}

impl BuscarInvitacion for EscrituraInvitacionesPg {
    /// Sin empresa fijada: en una transacción corta fija el hash del token en `app.token_hash` (lo que lee la política de
    /// solo lectura `por_token`) y lee la fila con él. El hash lo calcula PostgreSQL. Sin coincidencia, `None`.
    async fn por_token(&self, token: &str) -> Result<Option<Invitacion>, ErrorAlmacen> {
        let mut tx = transaccion(&self.pool).await?;
        let _: String = sqlx::query_scalar(concat!(
            "SELECT set_config('app.token_hash', ",
            hash_sql!("$1"),
            ", true)"
        ))
        .bind(token)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let fila: Option<FilaInvitacion> = sqlx::query_as(concat!(
            "SELECT i.id, i.empresa_id, i.email, i.nombre, i.rol_id, i.acceso, i.estado, i.invitado_por, i.envios,
                    i.expira_en, i.creado_en
             FROM usuarios.invitaciones i WHERE i.token_hash = ",
            hash_sql!("$1")
        ))
        .bind(token)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(|f| f.a_invitacion()).transpose()
    }
}
