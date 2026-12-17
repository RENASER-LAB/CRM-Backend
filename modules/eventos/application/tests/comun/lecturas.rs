//! Los puertos de lectura de eventos sobre la base de mentira: vistas armadas sin entidades de escritura, con lo mismo que
//! dará el SQL (embudo contado, alcance contado, sin guardar nada calculado).

use super::{Estado, Memoria};
use eventos_api::{InscripcionId, ProductoId};
use eventos_application::{
    AsistenteLeido, ContadorLeido, EmbudoLeido, EsperaLeida, EventoLeido, FechaLeida, InscritoDeProducto,
    InscritoLeido, LeerEspera, LeerEventos, LeerInscritos, Periodo, RecordatorioLeido, ResumenLeido,
};
use eventos_domain::EstadoInscripcion;
use kernel::{ContactoId, EmpresaId, ErrorAlmacen, Limite};
use time::OffsetDateTime;

pub(super) fn fecha_leida(
    f: &(
        eventos_api::FechaEventoId,
        ProductoId,
        eventos_domain::FechaEvento,
    ),
) -> FechaLeida {
    FechaLeida {
        id: f.0,
        producto: f.1,
        inicia_en: f.2.inicia_en(),
        termina_en: f.2.termina_en(),
        modalidad: f.2.modalidad().como_texto().into(),
        lugar: f.2.lugar().map(str::to_owned),
        enlace: f.2.enlace().map(str::to_owned),
        cupos: f.2.cupos().valor().and_then(|c| i32::try_from(c).ok()),
    }
}

fn inscrito(f: &super::FilaInscripcion) -> InscritoLeido {
    let i = &f.inscripcion;
    InscritoLeido {
        id: f.id,
        fecha: f.fecha,
        contacto: f.contacto,
        pedido_item: f.pedido_item,
        codigo: i.codigo().to_string(),
        estado: i.estado().como_texto().into(),
        acompanantes: i.acompanantes().cuantos(),
        limite_pago: i.limite_pago(),
        registrada_en: i.registrada_en(),
        llegada_en: i.llegada_en(),
        en_grupo_en: i.en_grupo_en(),
    }
}

/// El embudo de un producto: lo que cuenta la consulta, no lo que se guarda.
fn embudo(e: &Estado, producto: ProductoId) -> EmbudoLeido {
    let mut r = EmbudoLeido::default();
    for f in e.inscripciones.iter().filter(|f| f.producto == producto) {
        let i = &f.inscripcion;
        if i.estado() != EstadoInscripcion::Cancelada {
            r.registrados += 1;
        }
        if i.estado() == EstadoInscripcion::Confirmada {
            r.confirmados += 1;
        }
        if i.llegada_en().is_some() {
            r.asistieron += 1;
        }
    }
    r
}

fn evento(e: &Estado, producto: ProductoId) -> Option<EventoLeido> {
    let fila = e.eventos.iter().find(|f| f.producto == producto)?;
    let recordatorios = e
        .recordatorios
        .iter()
        .filter(|r| r.producto == producto)
        .map(|r| RecordatorioLeido {
            id: r.id,
            fecha: r.fecha,
            momento: r.recordatorio.momento().como_texto().into(),
            programado_para: r.recordatorio.programado_para(),
            estado: r.recordatorio.estado().como_texto().into(),
            sin_plantilla: r.plantilla.is_none(),
            alcance: u32::try_from(e.envios.iter().filter(|(rid, _)| *rid == r.id).count()).unwrap_or(0),
        })
        .collect();
    Some(EventoLeido {
        producto,
        dirige: fila.dirige.clone(),
        porcentaje_separacion: fila.porcentaje,
        enlace_grupo: fila.enlace_grupo.clone(),
        fechas: e
            .fechas
            .iter()
            .filter(|f| f.1 == producto)
            .map(fecha_leida)
            .collect(),
        embudo: embudo(e, producto),
        recordatorios,
    })
}

/// ¿Es próximo? Si alguna de sus fechas aún no empieza.
fn proximo(e: &EventoLeido, ahora: OffsetDateTime) -> bool {
    e.fechas.iter().any(|f| f.inicia_en >= ahora)
}

impl LeerEventos for Memoria {
    async fn de_productos(
        &self,
        _empresa: EmpresaId,
        productos: &[ProductoId],
        periodo: Periodo,
        ahora: OffsetDateTime,
        limite: Limite,
    ) -> Result<Vec<EventoLeido>, ErrorAlmacen> {
        let e = self.estado();
        let mut lista: Vec<EventoLeido> = productos
            .iter()
            .filter_map(|p| evento(&e, *p))
            .filter(|x| proximo(x, ahora) == (periodo == Periodo::Proximos))
            .collect();
        let primera = |x: &EventoLeido| x.fechas.iter().map(|f| f.inicia_en).min();
        lista.sort_by_key(primera);
        if periodo == Periodo::Realizados {
            lista.reverse();
        }
        lista.truncate(usize::from(limite.valor()));
        Ok(lista)
    }

    async fn evento(
        &self,
        _empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<Option<EventoLeido>, ErrorAlmacen> {
        Ok(evento(&self.estado(), producto))
    }

    async fn fecha(
        &self,
        _empresa: EmpresaId,
        fecha: eventos_api::FechaEventoId,
    ) -> Result<Option<FechaLeida>, ErrorAlmacen> {
        Ok(self
            .estado()
            .fechas
            .iter()
            .find(|f| f.0 == fecha)
            .map(fecha_leida))
    }

    async fn separaciones(
        &self,
        _empresa: EmpresaId,
        productos: &[ProductoId],
    ) -> Result<Vec<(ProductoId, u8)>, ErrorAlmacen> {
        let e = self.estado();
        Ok(e.eventos
            .iter()
            .filter(|f| productos.contains(&f.producto))
            .map(|f| (f.producto, f.porcentaje))
            .collect())
    }

    async fn resumen(
        &self,
        _empresa: EmpresaId,
        productos: &[ProductoId],
        ahora: OffsetDateTime,
    ) -> Result<ResumenLeido, ErrorAlmacen> {
        let e = self.estado();
        let mut r = ResumenLeido::default();
        for x in productos.iter().filter_map(|p| evento(&e, *p)) {
            if proximo(&x, ahora) {
                r.registrados_proximos += x.embudo.registrados;
            } else {
                r.registrados_realizados += x.embudo.registrados;
                r.asistieron_realizados += x.embudo.asistieron;
            }
        }
        Ok(r)
    }
}

impl LeerInscritos for Memoria {
    async fn de_evento(
        &self,
        _empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<InscritoLeido>, ErrorAlmacen> {
        let e = self.estado();
        Ok(e.inscripciones
            .iter()
            .filter(|f| f.producto == producto)
            .map(inscrito)
            .take(usize::from(limite.valor()))
            .collect())
    }

    async fn de_pago_de_eventos(
        &self,
        _empresa: EmpresaId,
        productos: &[ProductoId],
        tope: u32,
        despues: Option<(OffsetDateTime, InscripcionId)>,
    ) -> Result<Vec<InscritoDeProducto>, ErrorAlmacen> {
        let e = self.estado();
        let mut filas: Vec<_> = e
            .inscripciones
            .iter()
            .filter(|f| {
                productos.contains(&f.producto)
                    && f.pedido_item.is_some()
                    && despues
                        .is_none_or(|d| (f.inscripcion.registrada_en(), f.id.valor()) < (d.0, d.1.valor()))
            })
            .collect();
        filas.sort_by_key(|f| std::cmp::Reverse((f.inscripcion.registrada_en(), f.id.valor())));
        Ok(filas
            .into_iter()
            .take(tope as usize)
            .map(|f| InscritoDeProducto {
                producto: f.producto,
                inscrito: inscrito(f),
            })
            .collect())
    }

    async fn asistentes_de(
        &self,
        _empresa: EmpresaId,
        productos: &[ProductoId],
    ) -> Result<Vec<AsistenteLeido>, ErrorAlmacen> {
        let e = self.estado();
        Ok(e.inscripciones
            .iter()
            .filter(|f| {
                productos.contains(&f.producto) && f.inscripcion.estado() != EstadoInscripcion::Cancelada
            })
            .filter_map(|f| {
                f.inscripcion.llegada_en().map(|llegada_en| AsistenteLeido {
                    producto: f.producto,
                    contacto: f.contacto,
                    llegada_en,
                })
            })
            .collect())
    }

    async fn contador(
        &self,
        _empresa: EmpresaId,
        producto: ProductoId,
    ) -> Result<ContadorLeido, ErrorAlmacen> {
        let e = self.estado();
        let mut c = ContadorLeido::default();
        for f in e
            .inscripciones
            .iter()
            .filter(|f| f.producto == producto && f.inscripcion.estado() != EstadoInscripcion::Cancelada)
        {
            let n = f.inscripcion.ocupa();
            c.esperados += n;
            if f.inscripcion.llegada_en().is_some() {
                c.llegaron += n;
            }
        }
        Ok(c)
    }

    async fn de_puerta(
        &self,
        _empresa: EmpresaId,
        producto: ProductoId,
        codigo: Option<&str>,
        contactos: &[ContactoId],
        limite: Limite,
    ) -> Result<Vec<InscritoLeido>, ErrorAlmacen> {
        let e = self.estado();
        Ok(e.inscripciones
            .iter()
            .filter(|f| f.producto == producto)
            .filter(|f| {
                codigo.is_some_and(|c| f.inscripcion.codigo().to_string() == c)
                    || contactos.contains(&f.contacto)
            })
            .map(inscrito)
            .take(usize::from(limite.valor()))
            .collect())
    }
}

impl LeerEspera for Memoria {
    async fn de_evento(
        &self,
        _empresa: EmpresaId,
        producto: ProductoId,
        limite: Limite,
    ) -> Result<Vec<EsperaLeida>, ErrorAlmacen> {
        let e = self.estado();
        let vivas: Vec<usize> = e
            .fechas
            .iter()
            .filter(|x| x.1 == producto)
            .flat_map(|x| e.espera_viva(x.0))
            .collect();
        Ok(vivas
            .into_iter()
            .map(|i| &e.espera[i])
            .map(|f| EsperaLeida {
                id: f.id,
                fecha: f.fecha,
                contacto: f.contacto,
                desde: f.espera.desde(),
                ofrecido_en: f.espera.oferta().map(|o| o.ofrecida_en()),
                ofrecido_hasta: f.espera.oferta().map(|o| o.hasta()),
            })
            .take(usize::from(limite.valor()))
            .collect())
    }
}
