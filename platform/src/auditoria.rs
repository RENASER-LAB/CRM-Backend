//! Lo que comparten los módulos para guardar y leer su auditoría (spec 013, pieza C): el id del pedido en curso y las
//! sentencias comunes. Cada módulo tiene su propia tabla `<esquema>.auditoria` con la misma forma; las sentencias se
//! arman con [`sql_insertar_auditoria`] y [`sql_leer_auditoria`] para que el SQL quede fijo al compilar (sqlx 0.9 solo
//! acepta `&'static str`) y no se repita en cada módulo.
//!
//! Las usan los adaptadores de salida: `insertar` va DENTRO de la transacción del cambio (si una falla, se deshacen las
//! dos), `registrar_suelto` abre la suya y `leer` lee una página de una empresa.

use crate::bd::{error_almacen, transaccion_de};
use kernel::{
    ActorTipo, CursorAuditoria, EmpresaId, ErrorAlmacen, EventoAuditoria, Limite, RegistroAuditoria,
    Resultado, UsuarioId,
};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántos caracteres admite `id_pedido` (la tabla lo exige igual). Lo manda el cliente en `x-request-id`: sin tope,
/// cualquiera podría hacer fallar los cambios con un id enorme.
pub const MAXIMO_ID_PEDIDO: usize = 100;

tokio::task_local! {
    /// El `x-request-id` del pedido en curso. Lo fija [`con_id_de_pedido`] y lo lee [`id_de_pedido`].
    static ID_PEDIDO: String;
    /// Solo se marca cuando la capa de trazas necesita generar el identificador por falta de cabecera.
    pub(crate) static ID_GENERADO: ();
}

/// Corre `trabajo` con `id` como id del pedido en curso: lo que se audite dentro lo lleva en `id_pedido` sin que los
/// puertos lo pasen de mano en mano. Lo usa el middleware de [`crate::http::con_capas`] y las pruebas.
pub fn con_id_de_pedido<F: Future>(id: String, trabajo: F) -> impl Future<Output = F::Output> {
    ID_PEDIDO.scope(id, trabajo)
}

/// El id del pedido en curso, o `None` si no hay (una tarea de fondo o un pedido sin un id aceptable).
pub fn id_de_pedido() -> Option<String> {
    ID_PEDIDO.try_with(Clone::clone).ok()
}

/// Recupera la clave enviada por el cliente para reconocer repeticiones. Las trazas conservan también los ids generados.
pub fn id_del_cliente() -> Option<String> {
    if ID_GENERADO.try_with(|_| ()).is_ok() {
        None
    } else {
        id_de_pedido()
    }
}

/// El `x-request-id` si sirve para auditar: de 1 a [`MAXIMO_ID_PEDIDO`] caracteres, todos ASCII visibles. Un id raro se
/// descarta (la fila queda sin `id_pedido`) en vez de hacer fallar el pedido.
pub fn id_aceptable(valor: &str) -> Option<&str> {
    (!valor.is_empty() && valor.len() <= MAXIMO_ID_PEDIDO && valor.bytes().all(|b| b.is_ascii_graphic()))
        .then_some(valor)
}

/// El `INSERT` de una fila de auditoría en `<esquema>.auditoria`. Los parámetros van en el orden de [`insertar`]. El
/// JSON de `cambios` viaja como texto y se convierte en la base, para no sumar un `feature` de sqlx.
#[macro_export]
macro_rules! sql_insertar_auditoria {
    ($esquema:literal) => {
        concat!(
            "INSERT INTO ",
            $esquema,
            ".auditoria (empresa_id, actor_tipo, usuario_id, accion, entidad, entidad_id, cambios, herramienta, \
             resultado, id_pedido) \
             VALUES ($1, $2, $3, $4, $5, $6, $7::text::jsonb, $8, $9, $10)"
        )
    };
}

/// El `SELECT` de una página de `<esquema>.auditoria`, de la más nueva a la más vieja, después del cursor. Los parámetros
/// van en el orden de [`leer`].
#[macro_export]
macro_rules! sql_leer_auditoria {
    ($esquema:literal) => {
        concat!(
            "SELECT id, empresa_id, actor_tipo, usuario_id, accion, entidad, entidad_id, cambios::text AS cambios, \
             herramienta, resultado, id_pedido, creado_en FROM ",
            $esquema,
            ".auditoria WHERE empresa_id = $1 \
             AND ($2::timestamptz IS NULL OR (creado_en, id) < ($2::timestamptz, $3::uuid)) \
             ORDER BY creado_en DESC, id DESC LIMIT $4"
        )
    };
}

/// Inserta el evento con `sql` (de [`sql_insertar_auditoria`]) en la conexión dada, que tiene que ser la de la
/// transacción del cambio y ya estar fijada a la empresa del evento ([`crate::bd::fijar_empresa`]): la seguridad por fila rechaza
/// una fila de otra empresa. El `id_pedido` es el del evento o, si no lo trae, el del pedido en curso.
pub async fn insertar(
    conexion: &mut PgConnection,
    sql: &'static str,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    let autor = evento.autor();
    let id_pedido = evento.id_pedido().map(str::to_owned).or_else(id_de_pedido);
    sqlx::query(sql)
        .bind(evento.empresa().valor())
        .bind(autor.tipo().codigo())
        .bind(autor.usuario().map(UsuarioId::valor))
        .bind(evento.accion())
        .bind(evento.entidad())
        .bind(evento.entidad_id())
        .bind(evento.cambios().map(|c| c.a_json().to_string()))
        .bind(autor.herramienta())
        .bind(evento.resultado().codigo())
        .bind(id_pedido)
        .execute(conexion)
        .await
        .map_err(error_almacen)?;
    Ok(())
}

/// Guarda un evento suelto en su propia transacción, ya fijada a su empresa: lo que no va junto a un cambio (lo que la
/// IA pidió y se negó). Implementa [`kernel::RegistrarAuditoria`] en cada módulo.
pub async fn registrar_suelto(
    pool: &PgPool,
    sql: &'static str,
    evento: &EventoAuditoria,
) -> Result<(), ErrorAlmacen> {
    let mut tx = transaccion_de(pool, evento.empresa()).await?;
    insertar(&mut tx, sql, evento).await?;
    tx.commit().await.map_err(error_almacen)
}

/// Una fila tal como la devuelve [`sql_leer_auditoria`].
#[derive(sqlx::FromRow)]
struct Fila {
    id: Uuid,
    empresa_id: Uuid,
    actor_tipo: String,
    usuario_id: Option<Uuid>,
    accion: String,
    entidad: String,
    entidad_id: Option<Uuid>,
    cambios: Option<String>,
    herramienta: Option<String>,
    resultado: String,
    id_pedido: Option<String>,
    creado_en: OffsetDateTime,
}

impl Fila {
    /// Pasa la fila a [`RegistroAuditoria`]. Un tipo o un resultado fuera de la lista, o un JSON roto, no pueden salir de
    /// la tabla (sus restricciones lo impiden): si pasan, es una falla interna.
    fn a_registro(self) -> Result<RegistroAuditoria, ErrorAlmacen> {
        let interno = |que: &str| ErrorAlmacen::Interno(format!("auditoría con {que} inválido"));
        Ok(RegistroAuditoria {
            id: self.id,
            empresa: EmpresaId::desde(self.empresa_id),
            actor_tipo: ActorTipo::desde_codigo(&self.actor_tipo).ok_or_else(|| interno("actor_tipo"))?,
            usuario: self.usuario_id.map(UsuarioId::desde),
            accion: self.accion,
            entidad: self.entidad,
            entidad_id: self.entidad_id,
            cambios: self
                .cambios
                .map(|t| serde_json::from_str::<Value>(&t))
                .transpose()
                .map_err(|_| interno("cambios"))?,
            herramienta: self.herramienta,
            resultado: Resultado::desde_codigo(&self.resultado).ok_or_else(|| interno("resultado"))?,
            id_pedido: self.id_pedido,
            creado_en: self.creado_en,
        })
    }
}

/// Lee con `sql` (de [`sql_leer_auditoria`]) hasta `limite + 1` filas de la empresa, de la más nueva a la más vieja,
/// después de `despues`. Corre en una transacción fijada a la empresa: la seguridad por fila esconde lo ajeno. Implementa
/// [`kernel::ConsultaAuditoria`] en cada módulo.
pub async fn leer(
    pool: &PgPool,
    sql: &'static str,
    empresa: EmpresaId,
    despues: Option<CursorAuditoria>,
    limite: Limite,
) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
    let mut tx = transaccion_de(pool, empresa).await?;
    let filas: Vec<Fila> = sqlx::query_as(sql)
        .bind(empresa.valor())
        .bind(despues.map(|c| c.creado_en))
        .bind(despues.map(|c| c.id))
        .bind(i64::from(limite.valor()) + 1)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
    tx.commit().await.map_err(error_almacen)?;
    filas.into_iter().map(Fila::a_registro).collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn un_id_de_pedido_normal_se_acepta() {
        assert_eq!(
            id_aceptable("4f1c2b9e-0000-4000-8000-123456789abc"),
            Some("4f1c2b9e-0000-4000-8000-123456789abc")
        );
    }

    #[test]
    fn un_id_vacio_largo_o_con_caracteres_raros_se_descarta() {
        assert_eq!(id_aceptable(""), None);
        assert_eq!(
            id_aceptable(&"a".repeat(MAXIMO_ID_PEDIDO)).map(str::len),
            Some(MAXIMO_ID_PEDIDO)
        );
        assert_eq!(id_aceptable(&"a".repeat(MAXIMO_ID_PEDIDO + 1)), None);
        for raro in ["con espacio", "salto\nde linea", "ñandú", "tab\t"] {
            assert_eq!(id_aceptable(raro), None, "{raro:?}");
        }
    }

    #[tokio::test]
    async fn el_id_del_pedido_solo_existe_dentro_de_su_alcance() {
        assert_eq!(id_de_pedido(), None);
        let dentro = con_id_de_pedido("pedido-7".into(), async { id_de_pedido() }).await;
        assert_eq!(dentro.as_deref(), Some("pedido-7"));
        assert_eq!(id_de_pedido(), None);
    }

    #[test]
    fn una_fila_con_un_tipo_desconocido_es_una_falla_interna() {
        let fila = Fila {
            id: Uuid::nil(),
            empresa_id: Uuid::nil(),
            actor_tipo: "robot".into(),
            usuario_id: None,
            accion: "crear".into(),
            entidad: "empresa".into(),
            entidad_id: None,
            cambios: None,
            herramienta: None,
            resultado: "hecho".into(),
            id_pedido: None,
            creado_en: OffsetDateTime::UNIX_EPOCH,
        };
        assert!(matches!(fila.a_registro(), Err(ErrorAlmacen::Interno(_))));
    }
}
