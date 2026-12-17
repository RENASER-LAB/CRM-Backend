//! Las filas que leen las sentencias de escritura y cómo se vuelven tipos del dominio. Un dato guardado que ya no cumple su
//! regla es una falla nuestra (interna), nunca un error de quien pidió.

use eventos_api::{FechaEventoId, InscripcionId, PedidoItemId, ProductoId};
use eventos_application::InscripcionCargada;
use eventos_domain::{
    Acompanantes, CodigoEntrada, EstadoInscripcion, EstadoRecordatorio, Inscripcion, InscripcionGuardada,
    MomentoRecordatorio, Recordatorio,
};
use kernel::{ContactoId, ErrorAlmacen};
use sqlx::FromRow;
use time::OffsetDateTime;
use uuid::Uuid;

/// Un dato de eventos guardado que ya no cumple su regla.
pub(crate) fn corrupto(e: impl std::fmt::Display) -> ErrorAlmacen {
    ErrorAlmacen::Interno(format!("dato de eventos inválido en la base: {e}"))
}

/// Las columnas de una inscripción con lo que la liga a su evento. Es una macro para que cada sentencia siga siendo un literal.
macro_rules! columnas_de_inscripcion {
    () => {
        "i.id, i.fecha_evento_id, f.producto_id, i.contacto_id, i.pedido_item_id, i.codigo, i.estado, i.acompanantes, \
         i.limite_pago, i.registrada_en, i.llegada_en, i.en_grupo_en"
    };
}
pub(crate) use columnas_de_inscripcion;

/// La condición de quienes de verdad esperan, para una consulta con `eventos.lista_espera l`: sin los que ya tienen una
/// inscripción no cancelada en esa fecha, cuya oferta quedó cumplida (aclarado 8 del dueño). Es el único lugar donde se deduce
/// «cumplida»; la usan inscribir, ofrecer y la lectura.
macro_rules! sin_cumplidas {
    () => {
        "NOT EXISTS (SELECT 1 FROM eventos.inscripciones i
           WHERE i.empresa_id = l.empresa_id AND i.fecha_evento_id = l.fecha_evento_id AND i.contacto_id = l.contacto_id
             AND i.estado <> 'cancelada')"
    };
}
pub(crate) use sin_cumplidas;

/// Una inscripción tal como está en la base.
#[derive(FromRow)]
pub(crate) struct FilaInscripcion {
    id: Uuid,
    fecha_evento_id: Uuid,
    producto_id: Uuid,
    contacto_id: Uuid,
    pedido_item_id: Option<Uuid>,
    codigo: String,
    estado: String,
    acompanantes: i16,
    limite_pago: Option<OffsetDateTime>,
    registrada_en: OffsetDateTime,
    llegada_en: Option<OffsetDateTime>,
    en_grupo_en: Option<OffsetDateTime>,
}

impl FilaInscripcion {
    /// Arma la inscripción del dominio con lo guardado.
    pub(crate) fn a_dominio(self) -> Result<InscripcionCargada, ErrorAlmacen> {
        let inscripcion = Inscripcion::restaurar(InscripcionGuardada {
            codigo: CodigoEntrada::leer(&self.codigo).map_err(corrupto)?,
            estado: EstadoInscripcion::desde_texto(&self.estado).map_err(corrupto)?,
            acompanantes: Acompanantes::nuevo(self.acompanantes).map_err(corrupto)?,
            limite_pago: self.limite_pago,
            registrada_en: self.registrada_en,
            llegada_en: self.llegada_en,
            en_grupo_en: self.en_grupo_en,
        });
        Ok(InscripcionCargada {
            id: InscripcionId::desde(self.id),
            fecha: FechaEventoId::desde(self.fecha_evento_id),
            producto: ProductoId::desde(self.producto_id),
            contacto: ContactoId::desde(self.contacto_id),
            pedido_item: self.pedido_item_id.map(PedidoItemId::desde),
            inscripcion,
        })
    }
}

/// Un recordatorio tal como está en la base.
#[derive(FromRow)]
pub(crate) struct FilaRecordatorio {
    pub(crate) id: Uuid,
    pub(crate) fecha_evento_id: Uuid,
    pub(crate) producto_id: Uuid,
    momento: String,
    programado_para: OffsetDateTime,
    estado: String,
}

impl FilaRecordatorio {
    /// Arma el recordatorio del dominio con lo guardado.
    pub(crate) fn a_dominio(&self) -> Result<Recordatorio, ErrorAlmacen> {
        Ok(Recordatorio::restaurar(
            MomentoRecordatorio::desde_texto(&self.momento).map_err(corrupto)?,
            self.programado_para,
            EstadoRecordatorio::desde_texto(&self.estado).map_err(corrupto)?,
        ))
    }
}
