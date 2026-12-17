//! Lado de los comandos del adaptador de invitaciones: escribe en `usuarios.invitaciones` con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa y deja su fila de `usuarios.auditoria` en la MISMA transacción
//! (013-R9). El token nunca se guarda: PostgreSQL calcula su SHA-256 (`sha256`) y solo eso queda. Implementa
//! [`GuardarInvitacion`] y [`BuscarInvitacion`]; lo que solo lee está en `lectura.rs`.

use super::filas::FilaInvitacion;
use crate::auditoria::anotar;
use crate::escritura::{error_al_guardar, persona_de_correo};
use crate::filas::FilaMiembro;
use kernel::{Actor, Autor, EmpresaId, ErrorAlmacen, ROL_ADMINISTRADOR, UsuarioId};
use plataforma::bd::{error_almacen, transaccion, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;
use time::OffsetDateTime;
use usuarios_application::ports::outbound::{
    AltaInvitacion, BuscarInvitacion, ErrorGuardar, ErrorGuardarInvitacion, GuardarInvitacion,
    InvitacionGuardada, Reenvio,
};
use usuarios_domain::{
    ESPERA_ENTRE_ENVIOS, Invitacion, InvitacionId, MAX_ENVIOS_POR_INVITACION, MAX_INVITACIONES_POR_VENTANA,
    Miembro, TopeDeCorreo, VENTANA_DE_INVITACIONES,
};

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
    /// Arma el adaptador con el pool de conexiones de la aplicación (`crm_app`, sin superusuario: rige la seguridad por fila).
    /// Lo compone `apps/api` como el [`GuardarInvitacion`] y el [`BuscarInvitacion`] de los casos de uso de invitaciones.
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

/// Anula, con su auditoría, las invitaciones PENDIENTES de `invito` (la persona que dejó de ser Administrador activo) cuyo rol es el
/// de Administrador, dentro de la transacción en curso. Solo esas: las demás siguen. El rol se reconoce con los mismos datos que
/// [`usuarios_domain::es_rol_administrador`] (rol del sistema con el nombre del Administrador). La llama `usuarios::escritura` al degradar o
/// suspender a un Administrador; `autor` es quien hizo ese cambio.
pub(crate) async fn anular_las_de_administrador(
    tx: &mut sqlx::PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    invito: UsuarioId,
) -> Result<(), ErrorAlmacen> {
    let filas: Vec<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(
        "UPDATE usuarios.invitaciones SET estado = 'anulada', anulada_en = now(), actualizado_en = now()
         WHERE empresa_id = $1 AND invitado_por = $2 AND estado = 'pendiente'
           AND rol_id IN (SELECT id FROM usuarios.roles WHERE empresa_id = $1 AND es_sistema AND nombre = $3)"
    ))
    .bind(empresa.valor())
    .bind(invito.valor())
    .bind(ROL_ADMINISTRADOR)
    .fetch_all(&mut *tx)
    .await
    .map_err(error_almacen)?;
    for fila in filas {
        anotar(tx, &fila.al_cambiar_estado(autor, "anular")?).await?;
    }
    Ok(())
}

/// Cómo está una invitación ahora: su estado, cuántas veces se mandó y cuándo fue la última.
type EstadoActual = (String, i32, OffsetDateTime);

/// Lee cómo está la invitación en la transacción en curso; `None` si no existe en la empresa. Solo la usan los caminos en que
/// un `UPDATE` condicionado no tocó ninguna fila, para decir por qué: es la única sentencia de más de esos caminos.
async fn estado_actual(
    tx: &mut sqlx::PgConnection,
    empresa: EmpresaId,
    id: InvitacionId,
) -> Result<Option<EstadoActual>, ErrorAlmacen> {
    sqlx::query_as(
        "SELECT estado, envios, ultimo_envio_en FROM usuarios.invitaciones WHERE empresa_id = $1 AND id = $2",
    )
    .bind(empresa.valor())
    .bind(id.valor())
    .fetch_optional(tx)
    .await
    .map_err(error_almacen)
}

/// Por qué no se pudo anular: si no existe en la empresa, `NoExiste`; si existe pero ya no está pendiente, `NoPendiente`.
async fn por_que_no_anular(
    tx: &mut sqlx::PgConnection,
    empresa: EmpresaId,
    id: InvitacionId,
) -> Result<ErrorGuardarInvitacion, ErrorAlmacen> {
    Ok(match estado_actual(tx, empresa, id).await? {
        Some(_) => ErrorGuardarInvitacion::NoPendiente,
        None => ErrorGuardarInvitacion::NoExiste,
    })
}

/// Por qué no se pudo reenviar: `NoExiste`; `NoPendiente` si ya no lo está; y si lo está, el tope que se pasó según
/// [`Invitacion::comprobar_reenvio`], la misma regla que el `UPDATE` tiene en su `WHERE`.
async fn por_que_no_reenviar(
    tx: &mut sqlx::PgConnection,
    empresa: EmpresaId,
    id: InvitacionId,
    ahora: OffsetDateTime,
) -> Result<ErrorGuardarInvitacion, ErrorAlmacen> {
    Ok(match estado_actual(tx, empresa, id).await? {
        None => ErrorGuardarInvitacion::NoExiste,
        Some((estado, envios, ultimo)) if estado == "pendiente" => {
            match Invitacion::comprobar_reenvio(envios, ultimo, ahora) {
                Err(tope) => ErrorGuardarInvitacion::Tope(tope),
                Ok(()) => ErrorGuardarInvitacion::NoPendiente,
            }
        }
        Some(_) => ErrorGuardarInvitacion::NoPendiente,
    })
}

impl GuardarInvitacion for EscrituraInvitacionesPg {
    /// En una transacción fijada a la empresa: primero toma un candado de la empresa para las altas (se suelta al confirmar), de
    /// modo que dos altas a la vez se ordenan; mira que la persona no sea ya miembro; e inserta la invitación con el hash del
    /// token SOLO si la empresa creó menos de [`MAX_INVITACIONES_POR_VENTANA`] en [`VENTANA_DE_INVITACIONES`] (el conteo va en la
    /// misma sentencia, que arranca después del candado y por eso ve las altas ya confirmadas; contar sin candado dejaría pasar
    /// a las simultáneas). Sin fila es [`TopeDeCorreo::DemasiadasInvitaciones`]. Con la fila ya escrita aplica la regla del
    /// Administrador con el rol que la base acaba de dar ([`Facultad::puede_cambiar_rol`]): si no la cumple sale sin confirmar y
    /// todo se deshace. Anota `invitar` con [`FilaInvitacion::al_invitar`]. La base rechaza una segunda pendiente del mismo
    /// correo y un rol de otra empresa.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alta: &AltaInvitacion<'_>,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let es_miembro: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM usuarios.membresias m JOIN usuarios.usuarios u ON u.id = m.usuario_id
                            WHERE m.empresa_id = $1 AND u.email = $2)
             FROM (SELECT pg_advisory_xact_lock(hashtextextended($3, 0))) AS candado",
        )
        .bind(empresa.valor())
        .bind(alta.nueva.correo.como_texto())
        .bind(format!("usuarios.invitaciones:{}", empresa.valor()))
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        if es_miembro {
            return Err(ErrorGuardarInvitacion::YaEsMiembro);
        }
        let fila: Option<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(concat!(
            "INSERT INTO usuarios.invitaciones
                 (empresa_id, email, nombre, rol_id, acceso, token_hash, invitado_por, expira_en, creado_en, ultimo_envio_en)
             SELECT $1::uuid, $2::text, $3::text, $4::uuid, $5::text, ",
            hash_sql!("$6"),
            ", $7::uuid, $8::timestamptz, $9::timestamptz, $9::timestamptz
             WHERE (SELECT count(*) FROM usuarios.invitaciones WHERE empresa_id = $1 AND creado_en > $10) < $11"
        )))
        .bind(empresa.valor())
        .bind(alta.nueva.correo.como_texto())
        .bind(alta.nueva.nombre.como_texto())
        .bind(alta.rol.valor())
        .bind(alta.nueva.acceso.como_texto())
        .bind(alta.token)
        .bind(alta.invitado_por.map(UsuarioId::valor))
        .bind(alta.expira_en)
        .bind(alta.ahora)
        .bind(alta.ahora - VENTANA_DE_INVITACIONES)
        .bind(MAX_INVITACIONES_POR_VENTANA)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_crear)?;
        let fila = fila.ok_or(ErrorGuardarInvitacion::Tope(TopeDeCorreo::DemasiadasInvitaciones))?;
        if !alta.facultad.puede_cambiar_rol(None, fila.es_administrador()) {
            return Err(ErrorGuardarInvitacion::SoloAdministrador);
        }
        anotar(&mut tx, &fila.al_invitar(autor)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_guardada()?)
    }

    /// Un solo `UPDATE … RETURNING` que cambia el hash (el token anterior deja de servir), suma un envío, anota su hora y
    /// renueva el plazo, solo si sigue pendiente, se mandó menos de [`MAX_ENVIOS_POR_INVITACION`] veces y pasó
    /// [`ESPERA_ENTRE_ENVIOS`] desde el último envío (todo en el `WHERE`, así que dos reenvíos a la vez no pasan los dos: el
    /// segundo espera la fila y vuelve a mirar). Si no toca filas, [`por_que_no_reenviar`] dice si no existe, si ya no está
    /// pendiente o qué tope se pasó. Con la fila que devolvió el `UPDATE`, aplica la regla del Administrador (la de
    /// [`GuardarInvitacion::crear`]) antes de anotar: si no se cumple sale sin confirmar y se deshace el cambio de token. Anota
    /// `reenviar`.
    async fn reenviar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        id: InvitacionId,
        reenvio: &Reenvio<'_>,
    ) -> Result<InvitacionGuardada, ErrorGuardarInvitacion> {
        let Reenvio {
            token,
            expira_en,
            ahora,
            facultad,
        } = *reenvio;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(concat!(
            "UPDATE usuarios.invitaciones SET token_hash = ",
            hash_sql!("$3"),
            ", envios = envios + 1, expira_en = $4, ultimo_envio_en = $5, actualizado_en = now()
             WHERE empresa_id = $1 AND id = $2 AND estado = 'pendiente' AND envios < $6 AND ultimo_envio_en <= $7"
        )))
        .bind(empresa.valor())
        .bind(id.valor())
        .bind(token)
        .bind(expira_en)
        .bind(ahora)
        .bind(MAX_ENVIOS_POR_INVITACION)
        .bind(ahora - ESPERA_ENTRE_ENVIOS)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some(fila) = fila else {
            return Err(por_que_no_reenviar(&mut tx, empresa, id, ahora).await?);
        };
        // La misma regla que al crear, con el rol que devolvió este mismo UPDATE; si no se cumple, se deshace el cambio de token.
        if !facultad.puede_cambiar_rol(None, fila.es_administrador()) {
            return Err(ErrorGuardarInvitacion::SoloAdministrador);
        }
        anotar(&mut tx, &fila.al_reenviar(autor)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_guardada()?)
    }

    /// Un solo `UPDATE … RETURNING` que deja la pendiente anulada (no borra nada); si no toca filas, [`por_que_no_anular`]. Anota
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
            return Err(por_que_no_anular(&mut tx, empresa, id).await?);
        };
        anotar(&mut tx, &fila.al_cambiar_estado(autor, "anular")?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.a_guardada()?)
    }

    /// En una transacción fijada a la empresa de la invitación: la pasa a aceptada con un `UPDATE` que exige que SIGA
    /// pendiente y vigente en `ahora` y que su hash sea el del `token` con que se acepta (un reenvío simultáneo cambia el hash e
    /// invalida de verdad al token anterior; si dos pedidos compiten, uno solo toca la fila), crea la persona si es nueva
    /// ([`persona_de_correo`]) y su membresía con el rol y el nombre de la invitación, y anota `aceptar` y `agregar` con la
    /// persona como autora. Si la persona ya era miembro, deshace todo.
    async fn aceptar(
        &self,
        invitacion: &Invitacion,
        token: &str,
        ahora: OffsetDateTime,
    ) -> Result<Miembro, ErrorGuardarInvitacion> {
        let empresa = invitacion.empresa;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaInvitacion> = sqlx::query_as(invitacion_escrita_sql!(concat!(
            "UPDATE usuarios.invitaciones SET estado = 'aceptada', aceptada_en = $3, actualizado_en = $3
             WHERE empresa_id = $1 AND id = $2 AND estado = 'pendiente' AND expira_en > $3 AND token_hash = ",
            hash_sql!("$4")
        )))
        .bind(empresa.valor())
        .bind(invitacion.id.valor())
        .bind(ahora)
        .bind(token)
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
