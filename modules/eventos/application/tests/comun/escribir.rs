//! Los puertos de escritura de eventos sobre la base de mentira. Cada método aplica las reglas del dominio bajo un solo
//! candado, así que es todo o nada, y deja su fila de auditoría.

use super::{FilaEvento, FilaInscripcion, FilaRecordatorio, Memoria};
use eventos_api::{FechaEventoId, InscripcionId, PedidoItemId, ProductoId, RecordatorioId};
use eventos_application::{
    CambioEvento, CargarInscripcion, ErrorGuardar, EventoAntes, EventoCreado, FechaLeida, GuardarEvento,
    GuardarInscripcion, InscripcionCargada, InscripcionHecha, NuevaInscripcionPedida, NuevoEvento,
    ProductoLeido, RecordatorioAProgramar, RecordatorioReprogramado,
};
use eventos_domain::{CodigoEntrada, EsperaDeCupo, FechaEvento, Inscripcion, alcanza_para, cupos_libres};
use kernel::{Autor, EmpresaId, ErrorAlmacen};

/// Una falla interna del almacén con su texto.
pub(super) fn interno(e: impl std::fmt::Display) -> ErrorGuardar {
    ErrorGuardar::Almacen(ErrorAlmacen::Interno(e.to_string()))
}

/// Anota la fila de auditoría de un cambio, con el autor (la misma transacción que el cambio).
pub(super) fn auditar(m: &Memoria, accion: &str, autor: &Autor) {
    let _ = autor;
    m.estado().auditoria.push(accion.to_owned());
}

/// Agrega los recordatorios de una fecha a la «base».
fn guardar_recordatorios(
    m: &Memoria,
    fecha: FechaEventoId,
    producto: ProductoId,
    lista: &[RecordatorioAProgramar],
) {
    for r in lista {
        let id = RecordatorioId::desde(m.id());
        m.estado().recordatorios.push(FilaRecordatorio {
            id,
            fecha,
            producto,
            plantilla: r.plantilla,
            recordatorio: r.recordatorio,
        });
    }
}

impl GuardarEvento for Memoria {
    async fn crear_evento(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        nuevo: &NuevoEvento,
    ) -> Result<EventoCreado, ErrorGuardar> {
        if self.estado().fallar_al_guardar_evento {
            return Err(interno("falla simulada"));
        }
        let producto = ProductoId::desde(self.id());
        let fecha = FechaEventoId::desde(self.id());
        self.estado().productos.push(ProductoLeido {
            id: producto,
            marca: nuevo.producto.marca,
            nombre: nuevo.producto.nombre.clone(),
            precio_centavos: nuevo.producto.precio_centavos,
            moneda: nuevo.producto.moneda,
            estado: "a_la_venta".into(),
        });
        self.estado().eventos.push(FilaEvento {
            producto,
            dirige: nuevo.dirige.clone(),
            porcentaje: nuevo.porcentaje_separacion,
            enlace_grupo: nuevo.enlace_grupo.clone(),
        });
        self.estado().fechas.push((fecha, producto, nuevo.fecha.clone()));
        guardar_recordatorios(self, fecha, producto, &nuevo.recordatorios);
        auditar(self, "evento.crear", autor);
        Ok(EventoCreado { producto, fecha })
    }

    async fn editar_evento(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        producto: ProductoId,
        antes: &EventoAntes,
        cambio: &CambioEvento,
    ) -> Result<(), ErrorGuardar> {
        {
            let mut e = self.estado();
            let actual = e
                .productos
                .iter()
                .find(|p| p.id == producto)
                .ok_or(ErrorGuardar::NoExiste)?;
            let fila = e
                .eventos
                .iter()
                .find(|f| f.producto == producto)
                .ok_or(ErrorGuardar::NoExiste)?;
            let ahora = EventoAntes {
                nombre: actual.nombre.clone(),
                precio_centavos: actual.precio_centavos,
                dirige: fila.dirige.clone(),
                porcentaje_separacion: fila.porcentaje,
                enlace_grupo: fila.enlace_grupo.clone(),
            };
            if ahora != *antes {
                return Err(ErrorGuardar::Conflicto);
            }
            let p = e
                .productos
                .iter_mut()
                .find(|p| p.id == producto)
                .ok_or(ErrorGuardar::NoExiste)?;
            if let Some(n) = &cambio.nombre {
                p.nombre.clone_from(n);
            }
            if let Some(c) = cambio.precio_centavos {
                p.precio_centavos = c;
            }
            let f = e
                .eventos
                .iter_mut()
                .find(|f| f.producto == producto)
                .ok_or(ErrorGuardar::NoExiste)?;
            if let Some(d) = &cambio.dirige {
                f.dirige.clone_from(d);
            }
            if let Some(p) = cambio.porcentaje_separacion {
                f.porcentaje = p;
            }
            if let Some(g) = &cambio.enlace_grupo {
                f.enlace_grupo.clone_from(g);
            }
        }
        auditar(self, "evento.editar", autor);
        Ok(())
    }

    async fn agregar_fecha(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        producto: ProductoId,
        fecha: &FechaEvento,
        recordatorios: &[RecordatorioAProgramar],
    ) -> Result<FechaEventoId, ErrorGuardar> {
        if !self.estado().eventos.iter().any(|f| f.producto == producto) {
            return Err(ErrorGuardar::NoExiste);
        }
        let id = FechaEventoId::desde(self.id());
        self.estado().fechas.push((id, producto, fecha.clone()));
        guardar_recordatorios(self, id, producto, recordatorios);
        auditar(self, "fecha.agregar", autor);
        Ok(id)
    }

    async fn editar_fecha(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        fecha: FechaEventoId,
        antes: &FechaLeida,
        nueva: &FechaEvento,
        reprogramados: &[RecordatorioReprogramado],
    ) -> Result<(), ErrorGuardar> {
        {
            let mut e = self.estado();
            let f = e
                .fechas
                .iter()
                .find(|f| f.0 == fecha)
                .ok_or(ErrorGuardar::NoExiste)?;
            if super::lecturas::fecha_leida(f) != *antes {
                return Err(ErrorGuardar::Conflicto);
            }
            for r in reprogramados {
                let fila = e
                    .recordatorios
                    .iter()
                    .find(|x| x.id == r.id)
                    .ok_or(ErrorGuardar::NoExiste)?;
                if fila.recordatorio != r.antes {
                    return Err(ErrorGuardar::Conflicto);
                }
            }
            for r in reprogramados {
                if let Some(fila) = e.recordatorios.iter_mut().find(|x| x.id == r.id) {
                    fila.recordatorio = r.despues;
                }
            }
            if let Some(f) = e.fechas.iter_mut().find(|f| f.0 == fecha) {
                f.2 = nueva.clone();
            }
        }
        auditar(self, "fecha.editar", autor);
        Ok(())
    }
}

impl CargarInscripcion for Memoria {
    async fn por_id(
        &self,
        _empresa: EmpresaId,
        id: InscripcionId,
    ) -> Result<Option<InscripcionCargada>, ErrorAlmacen> {
        Ok(self
            .estado()
            .inscripciones
            .iter()
            .find(|f| f.id == id)
            .map(cargada))
    }

    async fn por_codigo(
        &self,
        _empresa: EmpresaId,
        producto: ProductoId,
        codigo: &CodigoEntrada,
    ) -> Result<Option<InscripcionCargada>, ErrorAlmacen> {
        Ok(self
            .estado()
            .inscripciones
            .iter()
            .find(|f| f.producto == producto && f.inscripcion.codigo() == codigo)
            .map(cargada))
    }
}

fn cargada(f: &FilaInscripcion) -> InscripcionCargada {
    InscripcionCargada {
        id: f.id,
        fecha: f.fecha,
        producto: f.producto,
        contacto: f.contacto,
        pedido_item: f.pedido_item,
        inscripcion: f.inscripcion.clone(),
    }
}

impl GuardarInscripcion for Memoria {
    async fn inscribir(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        p: &NuevaInscripcionPedida,
    ) -> Result<InscripcionHecha, ErrorGuardar> {
        let hecha = {
            let mut e = self.estado();
            let cupos = e
                .fechas
                .iter()
                .find(|f| f.0 == p.fecha)
                .map(|f| f.2.cupos())
                .ok_or(ErrorGuardar::NoExiste)?;
            if e.inscripciones
                .iter()
                .any(|f| f.fecha == p.fecha && f.contacto == p.contacto)
            {
                return Err(ErrorGuardar::YaInscrito);
            }
            let ocupantes: Vec<Inscripcion> = e
                .inscripciones
                .iter()
                .filter(|f| f.fecha == p.fecha)
                .map(|f| f.inscripcion.clone())
                .collect();
            let esperando: Vec<EsperaDeCupo> = e
                .espera_viva(p.fecha)
                .into_iter()
                .map(|i| &e.espera[i])
                .filter(|f| f.contacto != p.contacto)
                .map(|f| f.espera.clone())
                .collect();
            let libres = cupos_libres(cupos, &ocupantes, &esperando, p.ahora).map_err(interno)?;
            if !alcanza_para(libres, p.acompanantes.personas()) {
                return Err(ErrorGuardar::SinCupo);
            }
            let numero = e
                .inscripciones
                .iter()
                .filter(|f| f.inscripcion.codigo().prefijo() == &p.prefijo)
                .map(|f| f.inscripcion.codigo().numero())
                .max()
                .unwrap_or(0)
                + 1;
            let codigo = CodigoEntrada::nuevo(p.prefijo.clone(), numero).map_err(interno)?;
            e.siguiente += 2;
            let (id, item) = (
                InscripcionId::desde(super::uuid(e.siguiente)),
                PedidoItemId::desde(super::uuid(e.siguiente + 1)),
            );
            let inscripcion = Inscripcion::registrar(eventos_domain::NuevaInscripcion {
                codigo,
                acompanantes: p.acompanantes,
                limite_pago: p.limite_pago,
                gratuita: p.gratuita,
                ahora: p.ahora,
            });
            let pedido_item = (!p.gratuita).then_some(item);
            e.inscripciones.push(FilaInscripcion {
                id,
                fecha: p.fecha,
                producto: p.producto,
                contacto: p.contacto,
                pedido_item,
                inscripcion: inscripcion.clone(),
            });
            InscripcionHecha {
                id,
                inscripcion,
                pedido_item,
            }
        };
        auditar(self, "inscripcion.crear", autor);
        Ok(hecha)
    }

    async fn guardar_cambio(
        &self,
        _empresa: EmpresaId,
        autor: &Autor,
        id: InscripcionId,
        antes: &Inscripcion,
        despues: &Inscripcion,
    ) -> Result<(), ErrorGuardar> {
        {
            let mut e = self.estado();
            let fila = e
                .inscripciones
                .iter_mut()
                .find(|f| f.id == id)
                .ok_or(ErrorGuardar::NoExiste)?;
            if fila.inscripcion != *antes {
                return Err(ErrorGuardar::Conflicto);
            }
            fila.inscripcion = despues.clone();
        }
        auditar(self, "inscripcion.cambiar", autor);
        Ok(())
    }
}
