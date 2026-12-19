//! Lado de los comandos del evento: crear (con el producto de ventas, la fecha y los 3 recordatorios, todo o nada), editar, agregar
//! una fecha y editar una fecha con sus recordatorios. Toda operación corre en una transacción fijada a su empresa
//! ([`transaccion_de`]); cada cambio compara con el estado de antes (`UPDATE … WHERE` con los valores leídos) y anota su fila de
//! `eventos.auditoria` en la MISMA transacción. Las inscripciones, la lista de espera y los recordatorios están en sus archivos.

use crate::auditoria::{self, EVENTO, FECHA};
use crate::filas::corrupto;
use crate::ventas::{CambioDeProducto, VentasEnTransaccion};
use eventos_api::{FechaEventoId, ProductoId};
use eventos_application::{
    CambioEvento, ErrorGuardar, EventoAntes, EventoCreado, FechaLeida, GuardarEvento, Moneda, NuevoEvento,
    RecordatorioAProgramar, RecordatorioReprogramado,
};
use eventos_domain::FechaEvento;
use kernel::{Autor, EmpresaId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;
use ventas_api::{ErrorVentasApi, NuevoProductoDeEvento};

/// Escritura de eventos en PostgreSQL. `V` crea el producto y el pedido en la misma transacción ([`VentasEnTransaccion`]).
#[derive(Clone)]
pub struct EscrituraEventosPg<V> {
    pub(crate) pool: PgPool,
    pub(crate) ventas: V,
}

impl<V> EscrituraEventosPg<V> {
    /// Arma el adaptador sobre el pool de `crm_app`; lo crea `apps/api` y lo reciben los servicios como almacén.
    pub fn nuevo(pool: PgPool, ventas: V) -> Self {
        Self { pool, ventas }
    }
}

/// Traduce el error de ventas al de este puerto: lo que no existe es «no existe» (404), un dato que ventas rechaza es «dato
/// inválido» (422), lo que cambió desde que se leyó o una empresa suspendida es «conflicto» (409) y una falla de la base se
/// conserva (500 o 503).
pub(crate) fn error_de_ventas(e: ErrorVentasApi) -> ErrorGuardar {
    match e {
        ErrorVentasApi::EmpresaNoExiste | ErrorVentasApi::NoExiste(_) => ErrorGuardar::NoExiste,
        ErrorVentasApi::DatoInvalido { campo, motivo } => {
            ErrorGuardar::DatoInvalido(format!("{campo}: {motivo}"))
        }
        ErrorVentasApi::Conflicto(_) | ErrorVentasApi::EmpresaSuspendida => ErrorGuardar::Conflicto,
        ErrorVentasApi::Almacen(a) => ErrorGuardar::Almacen(a),
    }
}

/// Un error de SQLx al guardar: lo que apunta a algo que no es de la empresa es «no existe»; lo demás, falla de la base.
pub(crate) fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if matches!(&e, sqlx::Error::Database(d) if d.is_foreign_key_violation()) {
        return ErrorGuardar::NoExiste;
    }
    ErrorGuardar::Almacen(error_almacen(e))
}

/// El código de la moneda de un producto.
pub(crate) const fn codigo_de_moneda(m: Moneda) -> &'static str {
    match m {
        Moneda::Pen => "PEN",
        Moneda::Usd => "USD",
    }
}

/// Inserta una fecha y devuelve su id. Los cupos vacíos son «sin límite».
async fn insertar_fecha(
    c: &mut PgConnection,
    empresa: EmpresaId,
    producto: Uuid,
    fecha: &FechaEvento,
) -> Result<Uuid, ErrorGuardar> {
    let cupos = fecha
        .cupos()
        .valor()
        .map(i32::try_from)
        .transpose()
        .map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO eventos.fechas_evento (empresa_id, producto_id, inicia_en, termina_en, modalidad, lugar, enlace, cupos)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(empresa.valor())
    .bind(producto)
    .bind(fecha.inicia_en())
    .bind(fecha.termina_en())
    .bind(fecha.modalidad().como_texto())
    .bind(fecha.lugar())
    .bind(fecha.enlace())
    .bind(cupos)
    .fetch_one(&mut *c)
    .await
    .map_err(error_al_guardar)?;
    Ok(id)
}

/// Inserta los recordatorios de una fecha.
async fn insertar_recordatorios(
    c: &mut PgConnection,
    empresa: EmpresaId,
    fecha: Uuid,
    lista: &[RecordatorioAProgramar],
) -> Result<(), ErrorGuardar> {
    for r in lista {
        sqlx::query(
            "INSERT INTO eventos.recordatorios (empresa_id, fecha_evento_id, plantilla_id, momento, programado_para, estado)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(empresa.valor())
        .bind(fecha)
        .bind(r.plantilla.map(kernel::PlantillaId::valor))
        .bind(r.recordatorio.momento().como_texto())
        .bind(r.recordatorio.programado_para())
        .bind(r.recordatorio.estado().como_texto())
        .execute(&mut *c)
        .await
        .map_err(error_al_guardar)?;
    }
    Ok(())
}

impl<V: VentasEnTransaccion> GuardarEvento for EscrituraEventosPg<V> {
    /// Crea el producto en ventas, el evento, su primera fecha y sus recordatorios en UNA transacción: si algo falla no queda nada.
    async fn crear_evento(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        nuevo: &NuevoEvento,
    ) -> Result<EventoCreado, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let p = &nuevo.producto;
        let producto = self
            .ventas
            .crear_producto_de_evento(
                &mut tx,
                empresa,
                autor,
                NuevoProductoDeEvento {
                    marca: p.marca,
                    responsable: p.responsable,
                    nombre: p.nombre.clone(),
                    precio_centimos: p.precio_centavos,
                    moneda: codigo_de_moneda(p.moneda).into(),
                },
            )
            .await
            .map_err(error_de_ventas)?
            .valor();
        sqlx::query(
            "INSERT INTO eventos.eventos (empresa_id, producto_id, dirige, porcentaje_separacion, enlace_grupo)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(empresa.valor())
        .bind(producto)
        .bind(nuevo.dirige.as_deref())
        .bind(i16::from(nuevo.porcentaje_separacion))
        .bind(nuevo.enlace_grupo.as_deref())
        .execute(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let fecha = insertar_fecha(&mut tx, empresa, producto, &nuevo.fecha).await?;
        insertar_recordatorios(&mut tx, empresa, fecha, &nuevo.recordatorios).await?;
        let despues =
            json!({"producto_id": producto, "fecha_id": fecha, "recordatorios": nuevo.recordatorios.len()});
        auditoria::al_crear(&mut tx, autor, empresa, EVENTO, producto, despues).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(EventoCreado {
            producto: ProductoId::desde(producto),
            fecha: FechaEventoId::desde(fecha),
        })
    }

    /// Cambia el evento solo si sigue como `antes`; el nombre y el precio los cambia ventas en la misma transacción.
    async fn editar_evento(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        producto: ProductoId,
        antes: &EventoAntes,
        cambio: &CambioEvento,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let dirige = cambio.dirige.clone().unwrap_or_else(|| antes.dirige.clone());
        let porcentaje = cambio
            .porcentaje_separacion
            .unwrap_or(antes.porcentaje_separacion);
        let enlace = cambio
            .enlace_grupo
            .clone()
            .unwrap_or_else(|| antes.enlace_grupo.clone());
        let cambiadas = sqlx::query(
            "UPDATE eventos.eventos SET dirige = $3, porcentaje_separacion = $4, enlace_grupo = $5
             WHERE empresa_id = $1 AND producto_id = $2 AND dirige IS NOT DISTINCT FROM $6
               AND porcentaje_separacion = $7 AND enlace_grupo IS NOT DISTINCT FROM $8",
        )
        .bind(empresa.valor())
        .bind(producto.valor())
        .bind(dirige.as_deref())
        .bind(i16::from(porcentaje))
        .bind(enlace.as_deref())
        .bind(antes.dirige.as_deref())
        .bind(i16::from(antes.porcentaje_separacion))
        .bind(antes.enlace_grupo.as_deref())
        .execute(&mut *tx)
        .await
        .map_err(error_al_guardar)?
        .rows_affected();
        if cambiadas == 0 {
            return Err(ErrorGuardar::Conflicto);
        }
        let de_producto = CambioDeProducto {
            producto: ventas_api::ProductoId::desde(producto.valor()),
            nombre: cambio
                .nombre
                .clone()
                .filter(|n| *n != antes.nombre)
                .map(|n| (antes.nombre.clone(), n)),
            precio_centimos: cambio
                .precio_centavos
                .filter(|p| *p != antes.precio_centavos)
                .map(|p| (antes.precio_centavos, p)),
        };
        if de_producto.nombre.is_some() || de_producto.precio_centimos.is_some() {
            self.ventas
                .cambiar_producto(&mut tx, empresa, autor, &de_producto)
                .await
                .map_err(error_de_ventas)?;
        }
        let diferencias = [
            ("dirige", json!(antes.dirige), json!(dirige)),
            (
                "porcentaje_separacion",
                json!(antes.porcentaje_separacion),
                json!(porcentaje),
            ),
            ("enlace_grupo", json!(antes.enlace_grupo), json!(enlace)),
        ]
        .into_iter()
        .filter(|(_, a, d)| a != d)
        .collect();
        auditoria::al_cambiar(
            &mut tx,
            autor,
            empresa,
            "editar",
            EVENTO,
            producto.valor(),
            diferencias,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Agrega una fecha con sus recordatorios en UNA transacción; el evento tiene que existir en la empresa.
    async fn agregar_fecha(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        producto: ProductoId,
        fecha: &FechaEvento,
        recordatorios: &[RecordatorioAProgramar],
    ) -> Result<FechaEventoId, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id = insertar_fecha(&mut tx, empresa, producto.valor(), fecha).await?;
        insertar_recordatorios(&mut tx, empresa, id, recordatorios).await?;
        let despues =
            json!({"producto_id": producto.valor(), "inicia_en": fecha.inicia_en().unix_timestamp()});
        auditoria::al_crear(&mut tx, autor, empresa, FECHA, id, despues).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(FechaEventoId::desde(id))
    }

    /// Reemplaza la fecha solo si sigue como `antes` y reprograma sus recordatorios, también solo si siguen como estaban.
    async fn editar_fecha(
        &self,
        empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        antes: &FechaLeida,
        nueva: &FechaEvento,
        reprogramados: &[RecordatorioReprogramado],
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cupos = nueva
            .cupos()
            .valor()
            .map(i32::try_from)
            .transpose()
            .map_err(|e| ErrorGuardar::Almacen(corrupto(e)))?;
        let cambiadas = sqlx::query(
            "UPDATE eventos.fechas_evento SET inicia_en = $3, termina_en = $4, modalidad = $5, lugar = $6, enlace = $7, cupos = $8
             WHERE empresa_id = $1 AND id = $2 AND inicia_en = $9 AND termina_en IS NOT DISTINCT FROM $10
               AND modalidad = $11 AND lugar IS NOT DISTINCT FROM $12 AND enlace IS NOT DISTINCT FROM $13
               AND cupos IS NOT DISTINCT FROM $14",
        )
        .bind(empresa.valor())
        .bind(fecha.valor())
        .bind(nueva.inicia_en())
        .bind(nueva.termina_en())
        .bind(nueva.modalidad().como_texto())
        .bind(nueva.lugar())
        .bind(nueva.enlace())
        .bind(cupos)
        .bind(antes.inicia_en)
        .bind(antes.termina_en)
        .bind(&antes.modalidad)
        .bind(antes.lugar.as_deref())
        .bind(antes.enlace.as_deref())
        .bind(antes.cupos)
        .execute(&mut *tx)
        .await
        .map_err(error_al_guardar)?
        .rows_affected();
        if cambiadas == 0 {
            return Err(ErrorGuardar::Conflicto);
        }
        for r in reprogramados {
            let n = sqlx::query(
                "UPDATE eventos.recordatorios SET programado_para = $3, estado = $4
                 WHERE empresa_id = $1 AND id = $2 AND programado_para = $5 AND estado = $6",
            )
            .bind(empresa.valor())
            .bind(r.id.valor())
            .bind(r.despues.programado_para())
            .bind(r.despues.estado().como_texto())
            .bind(r.antes.programado_para())
            .bind(r.antes.estado().como_texto())
            .execute(&mut *tx)
            .await
            .map_err(error_al_guardar)?
            .rows_affected();
            if n == 0 {
                return Err(ErrorGuardar::Conflicto);
            }
        }
        let diferencias = vec![(
            "inicia_en",
            json!(antes.inicia_en.unix_timestamp()),
            json!(nueva.inicia_en().unix_timestamp()),
        )];
        let diferencias = diferencias.into_iter().filter(|(_, a, d)| a != d).collect();
        auditoria::al_cambiar(
            &mut tx,
            autor,
            empresa,
            "editar",
            FECHA,
            fecha.valor(),
            diferencias,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}
