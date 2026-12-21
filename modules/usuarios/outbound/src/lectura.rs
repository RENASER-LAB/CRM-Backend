//! Lado de las consultas del adaptador de usuarios: SQL directo que arma las vistas, sin pasar por las entidades del
//! dominio. Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por
//! fila que la escritura. Implementa [`LeerMiembros`], [`LeerRoles`], [`LeerPermisosRol`] (el rol con sus permisos y su
//! versión) y [`PersonasGlobales`] (que trae los permisos de cada membresía). No escribe nada (lo vigila
//! `architecture-tests`); lo que cambia datos está en `escritura.rs`.

use crate::auditoria::SQL_LEER;
use crate::filas::{FilaMiembro, leer_fila};
use kernel::{
    ConsultaAuditoria, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, MarcaId, Membresia, Permiso,
    RegistroAuditoria, RolId, UsuarioId, Version,
};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgConnection, PgPool};
use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};
use usuarios_api::{Destinatario, PersonaConPermiso, TOPE_CON_PERMISO, TOPE_DESTINATARIOS};
use usuarios_application::ports::outbound::{
    LeerMarcasDePersona, LeerMiembros, LeerPermisosRol, LeerRoles, PersonaConMarcas, PersonasGlobales,
};
use usuarios_application::{MiembroVista, PermisosRolVista, RolVista};
use usuarios_domain::{EstadoMembresia, marcas_visibles};
use uuid::Uuid;

/// Lectura de personas, roles y membresías en PostgreSQL.
#[derive(Clone)]
pub struct LecturaUsuariosPg {
    pool: PgPool,
}

impl LecturaUsuariosPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct FilaRol {
    id: Uuid,
    nombre: String,
    es_sistema: bool,
}

impl From<FilaRol> for RolVista {
    fn from(f: FilaRol) -> Self {
        Self {
            id: RolId::desde(f.id),
            nombre: f.nombre,
            es_sistema: f.es_sistema,
        }
    }
}

/// Lee los roles de la empresa, por nombre, dentro de la transacción ya abierta.
async fn leer_roles(con: &mut PgConnection, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorAlmacen> {
    let filas: Vec<FilaRol> = sqlx::query_as(
        "SELECT id, nombre, es_sistema FROM usuarios.roles WHERE empresa_id = $1 ORDER BY nombre",
    )
    .bind(empresa.valor())
    .fetch_all(con)
    .await
    .map_err(error_almacen)?;
    Ok(filas.into_iter().map(RolVista::from).collect())
}

impl LeerRoles for LecturaUsuariosPg {
    /// Solo lee: los roles de la empresa en una transacción fijada a ella, con [`leer_roles`]. Los roles base ya los
    /// creó el comando de crear la empresa (spec 007).
    async fn roles_de(&self, empresa: EmpresaId) -> Result<Vec<RolVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let roles = leer_roles(&mut tx, empresa).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(roles)
    }
}

/// ¿Es la primera vez que este proceso ve ese código desconocido? Guarda los códigos vistos en un conjunto (acotado por
/// el catálogo de la base) para que [`permisos_de`] lo anote una sola vez y no en cada pedido.
fn primera_vez(codigo: &str) -> bool {
    static VISTOS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    VISTOS
        .get_or_init(Default::default)
        .lock()
        .is_ok_and(|mut vistos| vistos.insert(codigo.to_owned()))
}

/// Los códigos de la base como permisos, sin repetir y en el orden del catálogo. Un código que este binario no conoce
/// (la base ya tiene el permiso de una fase más nueva) se deja fuera y se anota una sola vez ([`primera_vez`]): negar lo
/// desconocido es lo seguro. La usan [`LeerPermisosRol`] y la lectura de membresías.
fn permisos_de(codigos: &[String]) -> Vec<Permiso> {
    let mut permisos: Vec<Permiso> = codigos
        .iter()
        .filter_map(|c| {
            let p = Permiso::desde_codigo(c);
            if p.is_none() && primera_vez(c) {
                tracing::warn!(codigo = %c, "permiso desconocido en la base; se ignora");
            }
            p
        })
        .collect();
    permisos.sort_unstable();
    permisos.dedup();
    permisos
}

#[derive(FromRow)]
struct FilaPermisosRol {
    id: Uuid,
    nombre: String,
    es_sistema: bool,
    version: i32,
    permisos: Vec<String>,
}

impl LeerPermisosRol for LecturaUsuariosPg {
    /// Una sola sentencia, en una transacción fijada a la empresa: el rol y sus códigos de permiso juntos. Si el rol no
    /// es de la empresa, la seguridad por fila no lo deja ver y devuelve `None`.
    async fn permisos_de_rol(
        &self,
        empresa: EmpresaId,
        rol: RolId,
    ) -> Result<Option<PermisosRolVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaPermisosRol> = sqlx::query_as(
            "SELECT r.id, r.nombre, r.es_sistema, r.version,
                    ARRAY(SELECT rp.permiso_codigo FROM usuarios.rol_permisos rp
                          WHERE rp.empresa_id = r.empresa_id AND rp.rol_id = r.id) AS permisos
             FROM usuarios.roles r
             WHERE r.empresa_id = $1 AND r.id = $2",
        )
        .bind(empresa.valor())
        .bind(rol.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|f| {
            PermisosRolVista::nueva(
                RolVista {
                    id: RolId::desde(f.id),
                    nombre: f.nombre,
                    es_sistema: f.es_sistema,
                },
                Version(f.version),
                permisos_de(&f.permisos),
            )
        }))
    }
}

impl LeerMiembros for LecturaUsuariosPg {
    /// Una persona de la empresa con `miembro_sql!`, en una transacción fijada a su empresa.
    async fn miembro(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<MiembroVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = leer_fila(&mut tx, empresa, usuario).await?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaMiembro::a_vista).transpose()
    }

    /// Página por cursor (id de la persona mayor que `despues`), con filtros opcionales de estado y rol.
    async fn listar_miembros(
        &self,
        empresa: EmpresaId,
        estado: Option<EstadoMembresia>,
        rol: Option<RolId>,
        despues: Option<UsuarioId>,
        limite: Limite,
    ) -> Result<Vec<MiembroVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaMiembro> = sqlx::query_as(concat!(
            miembro_sql!("usuarios.membresias"),
            "AND ($2::text IS NULL OR m.estado = $2) AND ($3::uuid IS NULL OR m.rol_id = $3)
             AND ($4::uuid IS NULL OR u.id > $4) ORDER BY u.id LIMIT $5"
        ))
        .bind(empresa.valor())
        .bind(estado.map(EstadoMembresia::como_texto))
        .bind(rol.map(RolId::valor))
        .bind(despues.map(UsuarioId::valor))
        .bind(i64::from(limite.valor()) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaMiembro::a_vista).collect()
    }
}

#[derive(FromRow)]
struct FilaMembresia {
    empresa_id: Uuid,
    rol: String,
    activa: bool,
    permisos: Vec<String>,
    marcas: Vec<Uuid>,
}

impl From<FilaMembresia> for Membresia {
    /// Arma la membresía con los permisos de su rol y las marcas que ve: la regla del dominio ([`marcas_visibles`]) sobre su rol y
    /// las que le asignaron, sin quitar las archivadas (eso lo sabe `empresas`; ver la migración 0022). Un código que este
    /// binario no conoce (la base ya tiene el permiso de una fase más nueva) se deja fuera y se anota: negar lo desconocido es
    /// lo seguro, y no tumba el inicio de sesión.
    fn from(f: FilaMembresia) -> Self {
        let asignadas = f.marcas.into_iter().map(MarcaId::desde).collect();
        Self {
            empresa: EmpresaId::desde(f.empresa_id),
            permisos: permisos_de(&f.permisos),
            marcas: Some(marcas_visibles(&f.rol, asignadas)),
            rol: f.rol,
            activa: f.activa,
        }
    }
}

impl PersonasGlobales for LecturaUsuariosPg {
    /// `usuarios.usuarios` es global (sin seguridad por fila): se busca por su correo único. Una persona bloqueada no
    /// cuenta.
    async fn persona_por_correo(&self, correo: &str) -> Result<Option<UsuarioId>, ErrorAlmacen> {
        let id: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM usuarios.usuarios WHERE email = $1 AND estado = 'activo'")
                .bind(correo)
                .fetch_optional(&self.pool)
                .await
                .map_err(error_almacen)?;
        Ok(id.map(UsuarioId::desde))
    }

    /// Una sola sentencia: la función `usuarios.membresias_de` (migraciones 0005 y 0022) fija `app.usuario_id` y lee las
    /// membresías con los permisos de su rol y sus marcas asignadas, para que pedir las marcas de quien hace el pedido no cueste
    /// otro viaje (issue #49). Las políticas `propias` y `de_mis_roles` dejan ver solo lo de esa persona; si está bloqueada,
    /// ninguna.
    async fn membresias_de(&self, usuario: UsuarioId) -> Result<Vec<Membresia>, ErrorAlmacen> {
        let filas: Vec<FilaMembresia> = sqlx::query_as(
            "SELECT empresa_id, rol, activa, permisos, marcas FROM usuarios.membresias_de($1)",
        )
        .bind(usuario.valor())
        .fetch_all(&self.pool)
        .await
        .map_err(error_almacen)?;
        Ok(filas.into_iter().map(Membresia::from).collect())
    }

    /// Las personas activas con membresía activa en la empresa cuyo rol tiene el permiso, en una transacción fijada a ella.
    async fn personas_con_permiso(
        &self,
        empresa: EmpresaId,
        permiso: Permiso,
    ) -> Result<Vec<PersonaConPermiso>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT m.usuario_id, m.nombre FROM usuarios.membresias m
             JOIN usuarios.usuarios u ON u.id = m.usuario_id AND u.estado = 'activo'
             WHERE m.empresa_id = $1 AND m.estado = 'activa'
               AND EXISTS (SELECT 1 FROM usuarios.rol_permisos rp
                           WHERE rp.empresa_id = m.empresa_id AND rp.rol_id = m.rol_id AND rp.permiso_codigo = $2)
             ORDER BY m.nombre, m.usuario_id LIMIT $3",
        )
        .bind(empresa.valor())
        .bind(permiso.codigo())
        .bind(i64::try_from(TOPE_CON_PERMISO).unwrap_or(500))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(id, nombre)| PersonaConPermiso {
                id: UsuarioId::desde(id),
                nombre,
            })
            .collect())
    }

    /// Las personas con la membresía activa y la cuenta activa, con ese rol (por nombre), en una transacción fijada a la
    /// empresa ([`transaccion_de`]): la seguridad por fila no deja ver otra. Correo y nombre salen igual que en
    /// `miembro_sql!` (el nombre es el que le puso esa empresa).
    async fn activos_con_rol(
        &self,
        empresa: EmpresaId,
        rol: &str,
    ) -> Result<Vec<Destinatario>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<(Uuid, String, String)> = sqlx::query_as(
            "SELECT u.id, u.email, m.nombre
             FROM usuarios.membresias m
             JOIN usuarios.usuarios u ON u.id = m.usuario_id
             JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
             WHERE m.empresa_id = $1 AND r.nombre = $2 AND m.estado = 'activa' AND u.estado = 'activo'
             ORDER BY u.id LIMIT $3",
        )
        .bind(empresa.valor())
        .bind(rol)
        .bind(i64::from(TOPE_DESTINATARIOS))
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(id, correo, nombre)| Destinatario {
                usuario: UsuarioId::desde(id),
                correo,
                nombre,
            })
            .collect())
    }
}

impl LeerMarcasDePersona for LecturaUsuariosPg {
    /// Una sola sentencia y un solo viaje, sea cual sea la cantidad de personas: la función `usuarios.marcas_de_personas`
    /// (migración 0022) fija `app.empresa_id` y lee el rol y las marcas asignadas de las de la lista que son de esa empresa. Las
    /// que no, no salen. La usa el servicio de consultas para una persona o para el lote de asesores; no repite a quien se
    /// pide dos veces.
    async fn marcas_de_varias(
        &self,
        empresa: EmpresaId,
        usuarios: &[UsuarioId],
    ) -> Result<Vec<(UsuarioId, PersonaConMarcas)>, ErrorAlmacen> {
        let ids: Vec<Uuid> = usuarios.iter().map(|u| u.valor()).collect();
        let filas: Vec<(Uuid, String, Vec<Uuid>)> =
            sqlx::query_as("SELECT usuario_id, rol, marcas FROM usuarios.marcas_de_personas($1, $2)")
                .bind(empresa.valor())
                .bind(&ids)
                .fetch_all(&self.pool)
                .await
                .map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(usuario, rol, marcas)| {
                (
                    UsuarioId::desde(usuario),
                    PersonaConMarcas {
                        rol,
                        marcas: marcas.into_iter().map(MarcaId::desde).collect(),
                    },
                )
            })
            .collect())
    }

    /// Una sola sentencia, en una transacción fijada a la empresa: el nombre del rol y los ids de sus marcas asignadas,
    /// ordenados. Si la persona no es de la empresa, la seguridad por fila no la deja ver y devuelve `None`.
    async fn marcas_de(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<PersonaConMarcas>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(String, Vec<Uuid>)> = sqlx::query_as(
            "SELECT r.nombre,
                    ARRAY(SELECT mm.marca_id FROM usuarios.membresia_marcas mm
                          WHERE mm.empresa_id = m.empresa_id AND mm.membresia_id = m.id ORDER BY mm.marca_id)
             FROM usuarios.membresias m
             JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
             WHERE m.empresa_id = $1 AND m.usuario_id = $2",
        )
        .bind(empresa.valor())
        .bind(usuario.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|(rol, marcas)| PersonaConMarcas {
            rol,
            marcas: marcas.into_iter().map(MarcaId::desde).collect(),
        }))
    }
}

impl ConsultaAuditoria for LecturaUsuariosPg {
    /// La auditoría de la empresa en `usuarios.auditoria`, con [`plataforma::auditoria::leer`]: una página por cursor
    /// `(creado_en, id)` dentro de una transacción fijada a la empresa. Solo lee.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}

#[cfg(test)]
mod pruebas {
    use super::{Permiso, permisos_de, primera_vez};

    #[test]
    fn un_codigo_desconocido_se_anota_solo_la_primera_vez() {
        assert!(primera_vez("pruebas:codigo_nuevo"));
        assert!(!primera_vez("pruebas:codigo_nuevo"));
        assert!(primera_vez("pruebas:otro_codigo"));
    }

    #[test]
    fn los_permisos_salen_sin_repetir_en_el_orden_del_catalogo_y_sin_los_desconocidos() {
        let de_la_base: Vec<String> = ["roles:ver", "pruebas:futuro", "personas:ver", "roles:ver"]
            .map(String::from)
            .into();
        assert_eq!(
            permisos_de(&de_la_base),
            vec![Permiso::PersonasVer, Permiso::RolesVer]
        );
    }
}
