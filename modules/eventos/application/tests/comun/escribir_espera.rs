//! Los puertos de escritura de la lista de espera y de los recordatorios sobre la base de mentira (todo o nada, con auditoría).

use super::escribir::{auditar, interno};
use super::{FilaEspera, Memoria};
use eventos_api::{EsperaId, FechaEventoId, InscripcionId, RecordatorioId};
use eventos_application::{
    CargarRecordatorio, ErrorGuardar, GuardarEspera, GuardarRecordatorio, OfertaHecha, RecordatorioCargado,
};
use eventos_domain::{EsperaDeCupo, Inscripcion, Recordatorio, cupos_libres, ofrecer_cupo};
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, MensajeId};
use time::OffsetDateTime;

impl GuardarEspera for Memoria {
    async fn anotar(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        contacto: ContactoId,
        desde: OffsetDateTime,
    ) -> Result<EsperaId, ErrorGuardar> {
        let id = {
            let mut e = self.estado();
            if !e.fechas.iter().any(|f| f.0 == fecha) {
                return Err(ErrorGuardar::NoExiste);
            }
            if e.espera
                .iter()
                .any(|f| f.fecha == fecha && f.contacto == contacto)
            {
                return Err(ErrorGuardar::YaEnEspera);
            }
            if e.inscripciones.iter().any(|x| {
                x.fecha == fecha
                    && x.contacto == contacto
                    && x.inscripcion.estado() != eventos_domain::EstadoInscripcion::Cancelada
            }) {
                return Err(ErrorGuardar::YaInscrito);
            }
            e.siguiente += 1;
            let id = EsperaId::desde(super::uuid(e.siguiente));
            e.espera.push(FilaEspera {
                id,
                fecha,
                contacto,
                espera: EsperaDeCupo::nueva(contacto, desde),
            });
            id
        };
        auditar(self, "espera.anotar", autor);
        Ok(id)
    }

    async fn ofrecer_siguiente(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        ahora: OffsetDateTime,
    ) -> Result<Option<OfertaHecha>, ErrorGuardar> {
        let hecha = {
            let mut e = self.estado();
            let cupos = e
                .fechas
                .iter()
                .find(|f| f.0 == fecha)
                .map(|f| f.2.cupos())
                .ok_or(ErrorGuardar::NoExiste)?;
            let ocupantes: Vec<Inscripcion> = e
                .inscripciones
                .iter()
                .filter(|f| f.fecha == fecha)
                .map(|f| f.inscripcion.clone())
                .collect();
            let indices: Vec<usize> = e.espera_viva(fecha);
            let mut cola: Vec<EsperaDeCupo> = indices.iter().map(|&i| e.espera[i].espera.clone()).collect();
            let Some(libres) = cupos_libres(cupos, &ocupantes, &cola, ahora).map_err(interno)? else {
                return Ok(None);
            };
            let Some(contacto) = ofrecer_cupo(&mut cola, libres, ahora).map_err(interno)? else {
                return Ok(None);
            };
            let Some(pos) = cola.iter().position(|c| c.contacto() == contacto) else {
                return Ok(None);
            };
            let fila = &mut e.espera[indices[pos]];
            fila.espera = cola[pos].clone();
            cola[pos].oferta().map(|oferta| OfertaHecha {
                espera: fila.id,
                contacto,
                oferta,
            })
        };
        auditar(self, "espera.ofrecer", autor);
        Ok(hecha)
    }
}

impl CargarRecordatorio for Memoria {
    async fn por_id(
        &self,
        _empresa: EmpresaId,
        id: RecordatorioId,
    ) -> Result<Option<RecordatorioCargado>, ErrorAlmacen> {
        Ok(self
            .estado()
            .recordatorios
            .iter()
            .find(|r| r.id == id)
            .map(|r| RecordatorioCargado {
                id: r.id,
                fecha: r.fecha,
                producto: r.producto,
                recordatorio: r.recordatorio,
            }))
    }

    async fn de_fecha(
        &self,
        _empresa: EmpresaId,
        fecha: FechaEventoId,
    ) -> Result<Vec<RecordatorioCargado>, ErrorAlmacen> {
        Ok(self
            .estado()
            .recordatorios
            .iter()
            .filter(|r| r.fecha == fecha)
            .map(|r| RecordatorioCargado {
                id: r.id,
                fecha: r.fecha,
                producto: r.producto,
                recordatorio: r.recordatorio,
            })
            .collect())
    }
}

impl GuardarRecordatorio for Memoria {
    async fn registrar_envio(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        recordatorio: RecordatorioId,
        inscripcion: InscripcionId,
        _mensaje: Option<MensajeId>,
    ) -> Result<bool, ErrorGuardar> {
        let nuevo = self.estado().envios.insert((recordatorio, inscripcion));
        if nuevo {
            auditar(self, "recordatorio.envio", autor);
        }
        Ok(nuevo)
    }

    async fn guardar_cambio(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        id: RecordatorioId,
        antes: &Recordatorio,
        despues: &Recordatorio,
    ) -> Result<(), ErrorGuardar> {
        {
            let mut e = self.estado();
            let fila = e
                .recordatorios
                .iter_mut()
                .find(|r| r.id == id)
                .ok_or(ErrorGuardar::NoExiste)?;
            if fila.recordatorio != *antes {
                return Err(ErrorGuardar::Conflicto);
            }
            fila.recordatorio = *despues;
        }
        auditar(self, "recordatorio.cambiar", autor);
        Ok(())
    }
}
