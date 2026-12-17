//! Lado de los comandos del adaptador de usuarios: escribe membresías en PostgreSQL con seguridad por fila. Toda
//! operación corre en una transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y
//! escribir esa empresa. Implementa [`GuardarMiembro`], [`GuardarPermisosRol`] (reemplaza los permisos de un rol),
//! [`GuardarRolesBase`] (roles base y sus permisos iniciales) y [`RegistrarAuditoria`]; cada cambio de membresía o de
//! permisos de un rol anota su fila de `usuarios.auditoria` en esa MISMA transacción (013-R9). Lo que solo lee está en
//! `lectura.rs`.

use crate::administradores;
use crate::auditoria::{self, FilaCambio};
use crate::filas::leer_fila;
use kernel::{
    Autor, EmpresaId, ErrorAlmacen, EventoAuditoria, Permiso, ROL_ADMINISTRADOR, RegistrarAuditoria, RolId,
    UsuarioId, Version,
};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgPool;
use usuarios_application::ports::outbound::{
    ErrorGuardar, GuardarMiembro, GuardarPermisosRol, GuardarRolesBase,
};
use usuarios_domain::{
    EstadoMembresia, Facultad, Miembro, NuevoMiembro, ROLES_BASE, Rol, RolConPermisos, es_rol_administrador,
    permisos_iniciales,
};
use uuid::Uuid;

/// Escribe una membresía (`INSERT` o `UPDATE` sin `RETURNING`) y devuelve cómo quedó, en una sola sentencia: la
/// escritura va en un `WITH` y el `SELECT` lee su `RETURNING` con la persona y el rol. Trae también el rol y el estado de
/// ANTES (`old.`, PostgreSQL 18; en un `INSERT` vienen vacíos), con el nombre y el tipo del rol de antes: es lo que necesita
/// [`FilaCambio`] para anotar qué cambió y para aplicar la regla del Administrador con el rol vigente de esta misma escritura.
macro_rules! miembro_escrito_sql {
    ($escritura:literal) => {
        concat!(
            "WITH escrita AS (",
            $escritura,
            " RETURNING empresa_id, usuario_id, rol_id, nombre, estado, version, creado_en,
                         old.rol_id AS rol_antes, old.estado AS estado_antes) ",
            miembro_sql!(
                "escrita",
                ", m.rol_antes, m.estado_antes,
                    (SELECT ra.nombre FROM usuarios.roles ra
                     WHERE ra.empresa_id = m.empresa_id AND ra.id = m.rol_antes) AS rol_antes_nombre,
                    (SELECT ra.es_sistema FROM usuarios.roles ra
                     WHERE ra.empresa_id = m.empresa_id AND ra.id = m.rol_antes) AS rol_antes_es_sistema"
            )
        )
    };
}

/// Lo que devuelve la sentencia de cambiar los permisos de un rol: nombre, si es del sistema, versión nueva, y los
/// códigos que borró y los que insertó (los que alimentan la fila de auditoría).
type RolCambiado = (String, bool, i32, Vec<String>, Vec<String>);

/// La persona de ese correo dentro de la transacción en curso: la crea si es nueva y, si ya existe, la reutiliza sin tocar su
/// fila, que es compartida entre empresas. Es lo primero que hacen `agregar` y aceptar una invitación.
pub(crate) async fn persona_de_correo(
    tx: &mut sqlx::PgConnection,
    correo: &str,
    nombre: &str,
) -> Result<Uuid, ErrorAlmacen> {
    let nuevo: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, $2)
         ON CONFLICT ON CONSTRAINT usuarios_email_unico DO NOTHING
         RETURNING id",
    )
    .bind(correo)
    .bind(nombre)
    .fetch_optional(&mut *tx)
    .await
    .map_err(error_almacen)?;
    match nuevo {
        Some(id) => Ok(id),
        None => sqlx::query_scalar("SELECT id FROM usuarios.usuarios WHERE email = $1")
            .bind(correo)
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen),
    }
}

/// Escritura de membresías en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraUsuariosPg {
    pub(crate) pool: PgPool,
}

impl EscrituraUsuariosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce el error de escribir una membresía por el nombre de su restricción.
pub(crate) fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "membresias_unica") {
        ErrorGuardar::YaEsMiembro
    } else if viola_foranea(&e, "membresias_rol") {
        ErrorGuardar::RolNoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

impl GuardarMiembro for EscrituraUsuariosPg {
    /// En una transacción: crea la persona si su correo es nuevo (si ya existe, la reutiliza sin tocar su fila, que es
    /// compartida entre empresas) y la suma a la empresa con el nombre que esta le da (issue #3), con un solo `INSERT`
    /// que ya devuelve la membresía armada, y anota `agregar` con [`FilaCambio::al_agregar`]. La base rechaza una segunda
    /// membresía y un rol de otra empresa. Con la fila ya escrita, [`FilaCambio::exigir_administrador`] aplica la regla de
    /// la `facultad` al rol que la base acaba de dar; si no la cumple, sale sin confirmar y la transacción se deshace.
    async fn agregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevoMiembro,
        rol: RolId,
        facultad: Facultad,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let usuario = persona_de_correo(&mut tx, n.correo.como_texto(), n.nombre.como_texto()).await?;
        let fila: Option<FilaCambio> = sqlx::query_as(miembro_escrito_sql!(
            "INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, $4)"
        ))
        .bind(empresa.valor())
        .bind(usuario)
        .bind(rol.valor())
        .bind(n.nombre.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let cambio = fila.ok_or_else(|| {
            ErrorGuardar::Almacen(ErrorAlmacen::Interno("membresía recién creada no aparece".into()))
        })?;
        cambio.exigir_administrador(facultad)?;
        auditoria::anotar(&mut tx, &cambio.al_agregar(autor, empresa)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.fila.a_miembro()?)
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión y ya devuelve la membresía armada. Si no toca filas, lee con
    /// [`leer_fila`] para decir si no existe o si la versión cambió (solo en ese camino hay una segunda sentencia y no se
    /// anota nada). Con la fila ya escrita, [`FilaCambio::exigir_administrador`] aplica la regla de la `facultad` al rol de
    /// antes (el que tenía la fila bloqueada por este `UPDATE`) y al de ahora: si no la cumple sale sin confirmar y se
    /// deshace todo, sin carrera posible. Si cambió el rol, anota `cambiar_rol` con [`FilaCambio::al_cambiar_rol`]; si se
    /// pidió el mismo, sube la versión y no anota. Toma antes el candado de los Administradores de la empresa
    /// ([`administradores::bloquear`]); si la persona era un Administrador activo y deja de serlo,
    /// [`administradores::al_dejar_de_administrar`] cuida que quede otro (013-R15) y anula sus invitaciones de Administrador
    /// pendientes (013-R16), todo en esta transacción.
    async fn cambiar_rol(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        rol: RolId,
        version: Version,
        facultad: Facultad,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        administradores::bloquear(&mut tx, empresa).await?;
        let cambiada: Option<FilaCambio> = sqlx::query_as(miembro_escrito_sql!(
            "UPDATE usuarios.membresias SET rol_id = $3, version = version + 1, actualizado_en = now()
             WHERE empresa_id = $1 AND usuario_id = $2 AND version = $4"
        ))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(rol.valor())
        .bind(version.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let resultado = match cambiada {
            Some(c) => {
                c.exigir_administrador(facultad)?;
                if c.dejo_de_administrar() {
                    administradores::al_dejar_de_administrar(&mut tx, autor, empresa, usuario).await?;
                }
                if let Some(evento) = c.al_cambiar_rol(autor, empresa)? {
                    auditoria::anotar(&mut tx, &evento).await?;
                }
                Ok(c.fila.a_miembro()?)
            }
            None => match leer_fila(&mut tx, empresa, usuario).await? {
                Some(_) => Err(ErrorGuardar::ConflictoVersion),
                None => Err(ErrorGuardar::NoExiste),
            },
        };
        tx.commit().await.map_err(error_almacen)?;
        resultado
    }

    /// Lleva la membresía al estado dado con un solo `UPDATE … RETURNING`, siempre (cambie o no). La versión y la fecha
    /// solo se tocan si el estado de verdad cambia (`CASE WHEN estado <> $3`; en un `UPDATE`, el lado derecho ve la fila
    /// de antes): dos suspensiones a la vez suben la versión una sola vez y repetirla devuelve lo mismo. Si no hay
    /// fila, la persona no está en la empresa. Solo si cambió anota `suspender` o `activar`
    /// ([`FilaCambio::al_cambiar_estado`]). Con la fila ya escrita, [`FilaCambio::exigir_administrador_en_estado`] aplica la
    /// regla del Administrador al rol vigente de esa fila (el `UPDATE` la bloqueó): si la persona es Administrador y la
    /// `facultad` no lo permite, sale sin confirmar y se deshace todo. Suspender toma antes el candado de los Administradores y,
    /// si la persona era un Administrador activo, cuida que quede otro y anula sus invitaciones de Administrador pendientes
    /// ([`administradores::al_dejar_de_administrar`]); reactivar no.
    async fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        usuario: UsuarioId,
        estado: EstadoMembresia,
        facultad: Facultad,
    ) -> Result<Miembro, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        // Solo suspender puede quitarle un Administrador a la empresa: reactivar no toma el candado.
        if estado == EstadoMembresia::Suspendida {
            administradores::bloquear(&mut tx, empresa).await?;
        }
        let actual: Option<FilaCambio> = sqlx::query_as(miembro_escrito_sql!(
            "UPDATE usuarios.membresias SET
                version = CASE WHEN estado <> $3 THEN version + 1 ELSE version END,
                actualizado_en = CASE WHEN estado <> $3 THEN now() ELSE actualizado_en END,
                estado = $3
             WHERE empresa_id = $1 AND usuario_id = $2"
        ))
        .bind(empresa.valor())
        .bind(usuario.valor())
        .bind(estado.como_texto())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let cambio = actual.ok_or(ErrorGuardar::NoExiste)?;
        cambio.exigir_administrador_en_estado(facultad)?;
        if cambio.dejo_de_administrar() {
            administradores::al_dejar_de_administrar(&mut tx, autor, empresa, usuario).await?;
        }
        if let Some(evento) = cambio.al_cambiar_estado(autor, empresa)? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(cambio.fila.a_miembro()?)
    }
}

impl GuardarPermisosRol for EscrituraUsuariosPg {
    /// Una sola sentencia en una transacción fijada a la empresa: un `UPDATE` de la versión del rol, solo si coincide y si
    /// no es el rol protegido, y, con lo que ese `UPDATE` devuelve, borra los permisos del catálogo que ya no van (no los
    /// códigos que este binario no conoce) y agrega los nuevos
    /// (`ON CONFLICT DO NOTHING` deja los que ya estaban). El `UPDATE` bloquea la fila del rol: dos cambios a la vez se
    /// ordenan y el segundo ve la versión vieja. Lo que se borró y lo que se insertó vuelve con `RETURNING` (sin lecturas
    /// de más) y de ahí sale la fila de `cambiar_permisos` ([`auditoria::al_cambiar_permisos`]), que se anota en la misma
    /// transacción; si no cambió ningún permiso, no se anota. Si no toca ninguna fila, una segunda lectura dice por qué:
    /// no existe, es el protegido o la versión cambió.
    async fn reemplazar_permisos(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        rol: RolId,
        permisos: &[Permiso],
        version: Version,
    ) -> Result<RolConPermisos, ErrorGuardar> {
        let puestos: Vec<&str> = permisos.iter().map(|p| p.codigo()).collect();
        // Solo se quitan los permisos que este binario conoce y no se piden: un código de una fase más nueva, que
        // este binario no ve, no se borra por un PUT de un binario viejo.
        let quitados: Vec<&str> = Permiso::TODOS
            .iter()
            .filter(|p| !permisos.contains(p))
            .map(|p| p.codigo())
            .collect();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiado: Option<RolCambiado> = sqlx::query_as(
            "WITH rol AS (
                 UPDATE usuarios.roles SET version = version + 1
                 WHERE empresa_id = $1 AND id = $2 AND version = $3 AND NOT (es_sistema AND nombre = $4)
                 RETURNING id, nombre, es_sistema, version),
             quitados AS (
                 DELETE FROM usuarios.rol_permisos rp USING rol
                 WHERE rp.empresa_id = $1 AND rp.rol_id = rol.id AND rp.permiso_codigo = ANY($6::text[])
                 RETURNING rp.permiso_codigo),
             puestos AS (
                 INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
                 SELECT $1, rol.id, codigo FROM rol, unnest($5::text[]) AS codigo
                 ON CONFLICT DO NOTHING
                 RETURNING permiso_codigo)
             SELECT nombre, es_sistema, version,
                    ARRAY(SELECT permiso_codigo FROM quitados ORDER BY 1),
                    ARRAY(SELECT permiso_codigo FROM puestos ORDER BY 1)
             FROM rol",
        )
        .bind(empresa.valor())
        .bind(rol.valor())
        .bind(version.0)
        .bind(ROL_ADMINISTRADOR)
        .bind(puestos)
        .bind(quitados)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let resultado = match cambiado {
            Some((nombre, es_sistema, nueva, quitados, agregados)) => {
                if let Some(evento) =
                    auditoria::al_cambiar_permisos(autor, empresa, rol, &quitados, &agregados)?
                {
                    auditoria::anotar(&mut tx, &evento).await?;
                }
                Ok(RolConPermisos {
                    rol: Rol {
                        id: rol,
                        nombre,
                        es_sistema,
                    },
                    version: Version(nueva),
                    permisos: permisos.to_vec(),
                })
            }
            None => {
                let nombre: Option<(String, bool)> = sqlx::query_as(
                    "SELECT nombre, es_sistema FROM usuarios.roles WHERE empresa_id = $1 AND id = $2",
                )
                .bind(empresa.valor())
                .bind(rol.valor())
                .fetch_optional(&mut *tx)
                .await
                .map_err(error_almacen)?;
                Err(match nombre {
                    None => ErrorGuardar::RolNoEncontrado,
                    Some((n, sistema)) if es_rol_administrador(&n, sistema) => ErrorGuardar::RolProtegido,
                    Some(_) => ErrorGuardar::ConflictoVersion,
                })
            }
        };
        tx.commit().await.map_err(error_almacen)?;
        resultado
    }
}

impl GuardarRolesBase for EscrituraUsuariosPg {
    /// Una sola sentencia en una transacción fijada a la empresa. Crea los [`ROLES_BASE`] que falten y, solo a los que
    /// acaba de crear, les da sus [`permisos_iniciales`] (un `WITH` lee lo que insertó con `RETURNING`). `ON CONFLICT DO
    /// NOTHING` deja los roles que ya existen sin tocar y no los devuelve, así que repetirlo no duplica nada ni
    /// devuelve un permiso que el Administrador ya le quitó a un rol. Dos pedidos a la vez: el que pierde la carrera no
    /// recibe filas del rol y no agrega permisos.
    ///
    /// Además repara una sola cosa: si el rol protegido (el Administrador, [`es_rol_administrador`]) existe con cero permisos
    /// (lo creó un binario anterior a la 0005), se le dan todos los del catálogo. Es seguro porque nadie puede cambiar sus
    /// permisos, así que cero solo puede ser un rol a medio crear; a ningún otro rol se le devuelve nada, porque un rol
    /// vacío puede ser lo que el Administrador quiso.
    async fn asegurar_roles_base(&self, empresa: EmpresaId) -> Result<(), ErrorAlmacen> {
        let (roles, permisos): (Vec<&str>, Vec<&str>) = ROLES_BASE
            .into_iter()
            .flat_map(|rol| {
                permisos_iniciales(rol)
                    .into_iter()
                    .map(move |p| (rol, p.codigo()))
            })
            .unzip();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        sqlx::query(
            "WITH nuevos AS (
                 INSERT INTO usuarios.roles (empresa_id, nombre, es_sistema)
                 SELECT $1, nombre, true FROM unnest($2::text[]) AS nombre
                 ON CONFLICT ON CONSTRAINT roles_nombre_unico DO NOTHING
                 RETURNING id, nombre),
             iniciales AS (
                 INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
                 SELECT $1, n.id, p.permiso
                 FROM nuevos n
                 JOIN unnest($3::text[], $4::text[]) AS p(rol, permiso) ON p.rol = n.nombre)
             INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
             SELECT $1, r.id, p.codigo
             FROM usuarios.roles r CROSS JOIN usuarios.permisos p
             WHERE r.empresa_id = $1 AND r.es_sistema AND r.nombre = $5
               AND NOT EXISTS (SELECT 1 FROM usuarios.rol_permisos rp
                               WHERE rp.empresa_id = r.empresa_id AND rp.rol_id = r.id)
             ON CONFLICT DO NOTHING",
        )
        .bind(empresa.valor())
        .bind(ROLES_BASE.as_slice())
        .bind(roles)
        .bind(permisos)
        .bind(ROL_ADMINISTRADOR)
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)
    }
}

impl RegistrarAuditoria for EscrituraUsuariosPg {
    /// Guarda un evento suelto de una empresa en `usuarios.auditoria`, en su propia transacción, con
    /// [`plataforma::auditoria::registrar_suelto`].
    async fn registrar(&self, evento: &EventoAuditoria) -> Result<(), ErrorAlmacen> {
        plataforma::auditoria::registrar_suelto(&self.pool, auditoria::SQL_INSERTAR, evento).await
    }
}
