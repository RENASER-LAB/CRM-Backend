//! Distingue «ya lo tiene MI empresa» de «ya es de OTRA» cuando un alta choca con una restricción única global (el teléfono y el
//! `client_id` de un número, la cuenta de un canal: issue #28). Lo ajeno no se ve con la seguridad por fila puesta, así que se
//! pregunta con una transacción nueva fijada a la empresa: si la fila aparece es suya; si no, es de otra. Lo usan los tres
//! altas y ediciones que escriben esos valores ([`crate::administracion`] y [`crate::canales`]).

use conversaciones_application::ports::outbound::ErrorGuardar;
use kernel::EmpresaId;
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{PgPool, Postgres, Transaction};

/// El valor que chocó, con lo que hace falta para buscarlo en la empresa.
pub(crate) enum Repetido<'a> {
    /// El teléfono de un número de WhatsApp.
    Telefono(&'a str),
    /// La cuenta de servicio del bot de un número.
    ClienteBot(&'a str),
    /// La cuenta de un canal (plataforma e `id_externo`).
    Cuenta {
        plataforma: &'a str,
        id_externo: &'a str,
    },
}

impl Repetido<'_> {
    /// El nombre del campo, igual al que lleva [`ErrorGuardar::YaExiste`].
    fn campo(&self) -> &'static str {
        match self {
            Self::Telefono(_) => "teléfono",
            Self::ClienteBot(_) => "client_id",
            Self::Cuenta { .. } => "id_externo",
        }
    }

    /// ¿Lo tiene la empresa? Con la seguridad por fila fijada a ella, lo ajeno no aparece.
    async fn lo_tiene(&self, pool: &PgPool, empresa: EmpresaId) -> Result<bool, ErrorGuardar> {
        let mut tx = transaccion_de(pool, empresa).await?;
        let consulta = match self {
            Self::Telefono(t) => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM conversaciones.lineas_whatsapp WHERE empresa_id = $1 AND telefono_e164 = $2)",
            )
            .bind(empresa.valor())
            .bind(*t),
            Self::ClienteBot(c) => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM conversaciones.lineas_whatsapp WHERE empresa_id = $1 AND client_id = $2)",
            )
            .bind(empresa.valor())
            .bind(*c),
            Self::Cuenta { plataforma, id_externo } => sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM conversaciones.canales
                                WHERE empresa_id = $1 AND plataforma = $2 AND id_externo = $3)",
            )
            .bind(empresa.valor())
            .bind(*plataforma)
            .bind(*id_externo),
        };
        let suya: bool = consulta.fetch_one(&mut *tx).await.map_err(error_almacen)?;
        tx.rollback().await.map_err(error_almacen)?;
        Ok(suya)
    }
}

/// Cierra la transacción que falló y decide el error: si `e` no es [`ErrorGuardar::YaExiste`] lo devuelve igual; si lo es, busca
/// en `candidatos` el campo que chocó y, si la empresa no lo tiene, lo vuelve [`ErrorGuardar::EnOtraEmpresa`] y deja la causa real
/// en las trazas con el id de la empresa y el campo (nunca el valor: el teléfono no se registra). Cuál se le dice a quién lo
/// decide el caso de uso.
pub(crate) async fn resolver(
    pool: &PgPool,
    empresa: EmpresaId,
    tx: Transaction<'static, Postgres>,
    e: ErrorGuardar,
    candidatos: &[Repetido<'_>],
) -> ErrorGuardar {
    // Una transacción abortada no sirve: se descarta antes de preguntar con otra.
    if let Err(r) = tx.rollback().await {
        return ErrorGuardar::Almacen(error_almacen(r));
    }
    let ErrorGuardar::YaExiste(campo) = e else {
        return e;
    };
    let Some(r) = candidatos.iter().find(|r| r.campo() == campo) else {
        return e;
    };
    match r.lo_tiene(pool, empresa).await {
        Ok(true) => e,
        Ok(false) => {
            tracing::warn!(empresa = %empresa.valor(), campo, "alta rechazada: el valor ya es de otra empresa");
            ErrorGuardar::EnOtraEmpresa(campo)
        }
        Err(otro) => otro,
    }
}
