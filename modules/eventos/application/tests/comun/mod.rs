//! Dobles en memoria de los puertos de eventos, con el mismo contrato que `eventos-outbound` (LSP): lo todo-o-nada se
//! resuelve bajo un solo candado y las reglas las aplica el dominio, igual que lo hará el adaptador de PostgreSQL. También
//! cuenta los viajes a contactos y ventas para comprobar que no hay N+1.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

mod escribir;
mod escribir_espera;
mod lecturas;
mod puertos;
mod servicios;

pub use servicios::*;

use eventos_api::{EsperaId, FechaEventoId, InscripcionId, PedidoItemId, ProductoId, RecordatorioId};
use eventos_application::{CobroLeido, ContactoLeido, DevolucionLeida, Moneda, ProductoLeido};
use eventos_domain::{
    Cupos, EsperaDeCupo, FechaEvento, Inscripcion, Modalidad, MomentoRecordatorio, NuevaFecha, Recordatorio,
};
use kernel::{
    Actor, ContactoId, EmpresaId, MarcaId, MarcasVisibles, Membresia, MensajeId, Permiso, PlantillaId,
    UsuarioId,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

/// El instante `año-mes-día hora:minuto` en Lima (UTC-5).
pub fn lima(anio: i32, mes: u8, dia: u8, hora: u8, minuto: u8) -> OffsetDateTime {
    let fecha = Date::from_calendar_date(anio, Month::try_from(mes).unwrap(), dia).unwrap();
    PrimitiveDateTime::new(fecha, Time::from_hms(hora, minuto, 0).unwrap())
        .assume_offset(UtcOffset::from_hms(-5, 0, 0).unwrap())
}

/// Un id de prueba con su número.
pub fn uuid(n: u128) -> uuid::Uuid {
    uuid::Uuid::from_u128(n)
}

pub struct FilaInscripcion {
    pub id: InscripcionId,
    pub fecha: FechaEventoId,
    pub producto: ProductoId,
    pub contacto: ContactoId,
    pub pedido_item: Option<PedidoItemId>,
    pub inscripcion: Inscripcion,
}

pub struct FilaEspera {
    pub id: EsperaId,
    pub fecha: FechaEventoId,
    pub contacto: ContactoId,
    pub espera: EsperaDeCupo,
}

pub struct FilaRecordatorio {
    pub id: RecordatorioId,
    pub fecha: FechaEventoId,
    pub producto: ProductoId,
    pub plantilla: Option<PlantillaId>,
    pub recordatorio: Recordatorio,
}

pub struct FilaEvento {
    pub producto: ProductoId,
    pub dirige: Option<String>,
    pub porcentaje: u8,
    pub enlace_grupo: Option<String>,
}

/// Todo lo que «guarda la base».
#[derive(Default)]
pub struct Estado {
    pub empresas: HashSet<EmpresaId>,
    pub suspendidas: HashSet<EmpresaId>,
    pub marcas: HashMap<UsuarioId, MarcasVisibles>,
    pub ahora: Option<OffsetDateTime>,
    pub productos: Vec<ProductoLeido>,
    pub eventos: Vec<FilaEvento>,
    pub fechas: Vec<(FechaEventoId, ProductoId, FechaEvento)>,
    pub inscripciones: Vec<FilaInscripcion>,
    pub espera: Vec<FilaEspera>,
    pub recordatorios: Vec<FilaRecordatorio>,
    pub envios: HashSet<(RecordatorioId, InscripcionId)>,
    pub cobros: HashMap<PedidoItemId, CobroLeido>,
    pub contactos: Vec<ContactoLeido>,
    /// Las devoluciones por aprobar que diría ventas, en cualquier orden.
    pub devoluciones: Vec<DevolucionLeida>,
    pub plantillas: HashMap<&'static str, PlantillaId>,
    pub auditoria: Vec<String>,
    pub siguiente: u128,
    pub viajes_cobros: usize,
    pub viajes_contactos: usize,
    pub fallar_al_guardar_evento: bool,
    /// Las compras posteriores que ventas diría que existen: (evento, contacto).
    pub compras_posteriores: HashSet<(ProductoId, ContactoId)>,
}

impl Estado {
    /// Los índices de quienes de verdad esperan en una fecha: sin los que ya tienen una inscripción en ella,
    /// incluso si luego cancelaron. Reproduce el filtro de eventos-outbound (#71).
    pub fn espera_viva(&self, fecha: FechaEventoId) -> Vec<usize> {
        (0..self.espera.len())
            .filter(|&i| {
                let f = &self.espera[i];
                f.fecha == fecha
                    && !self
                        .inscripciones
                        .iter()
                        .any(|x| x.fecha == fecha && x.contacto == f.contacto)
            })
            .collect()
    }
}

/// La base de mentira: se clona para dársela a cada servicio.
#[derive(Clone, Default)]
pub struct Memoria(pub Arc<Mutex<Estado>>);

impl Memoria {
    /// Abre el candado de la «base».
    pub fn estado(&self) -> MutexGuard<'_, Estado> {
        self.0.lock().unwrap()
    }

    /// Una base con la empresa y las 3 plantillas de los recordatorios, y la hora fija.
    pub fn nueva(empresa: EmpresaId, ahora: OffsetDateTime) -> Self {
        let m = Self::default();
        {
            let mut e = m.estado();
            e.empresas.insert(empresa);
            e.ahora = Some(ahora);
            e.siguiente = 1000;
            for (i, momento) in MomentoRecordatorio::INICIALES.into_iter().enumerate() {
                e.plantillas
                    .insert(momento.como_texto(), PlantillaId::desde(uuid(9000 + i as u128)));
            }
        }
        m
    }

    /// Un id nuevo, como el `uuidv7()` de la base.
    pub fn id(&self) -> uuid::Uuid {
        let mut e = self.estado();
        e.siguiente += 1;
        uuid(e.siguiente)
    }

    /// Cambia la hora fija.
    pub fn poner_hora(&self, ahora: OffsetDateTime) {
        self.estado().ahora = Some(ahora);
    }

    /// Agrega un producto de tipo evento con su evento y su primera fecha. Devuelve sus ids.
    pub fn evento(
        &self,
        marca: MarcaId,
        nombre: &str,
        precio_centavos: i64,
        cupos: Option<i32>,
    ) -> (ProductoId, FechaEventoId) {
        let producto = ProductoId::desde(self.id());
        let fecha = FechaEventoId::desde(self.id());
        let datos = FechaEvento::nueva(NuevaFecha {
            inicia_en: lima(2026, 12, 20, 18, 0),
            termina_en: None,
            modalidad: Modalidad::Presencial,
            lugar: Some("Auditorio".into()),
            enlace: None,
            cupos: Cupos::desde_base(cupos).unwrap(),
        })
        .unwrap();
        let mut e = self.estado();
        e.productos.push(ProductoLeido {
            id: producto,
            marca,
            nombre: nombre.into(),
            precio_centavos,
            moneda: Moneda::Pen,
            estado: "a_la_venta".into(),
        });
        e.eventos.push(FilaEvento {
            producto,
            dirige: None,
            porcentaje: 50,
            enlace_grupo: None,
        });
        e.fechas.push((fecha, producto, datos));
        (producto, fecha)
    }

    /// Un evento gratis ya realizado (empezó el 1/11/2026, antes de la hora fija de las pruebas).
    pub fn evento_realizado(&self, marca: MarcaId, nombre: &str) -> (ProductoId, FechaEventoId) {
        let (producto, fecha) = self.evento(marca, nombre, 0, None);
        let pasada = FechaEvento::nueva(NuevaFecha {
            inicia_en: lima(2026, 11, 1, 9, 0),
            termina_en: None,
            modalidad: Modalidad::Virtual,
            lugar: None,
            enlace: None,
            cupos: Cupos::ILIMITADOS,
        })
        .unwrap();
        self.estado().fechas.iter_mut().find(|f| f.0 == fecha).unwrap().2 = pasada;
        (producto, fecha)
    }

    /// Agrega un contacto con nombre, DNI y teléfono.
    pub fn contacto(&self, n: u128, nombre: &str, dni: &str, telefono: &str) -> ContactoId {
        let id = ContactoId::desde(uuid(n));
        self.estado().contactos.push(ContactoLeido {
            id,
            nombre: nombre.into(),
            dni: Some(dni.into()),
            telefono: Some(telefono.into()),
        });
        id
    }

    /// Fija lo que ventas cobraría por un ítem.
    pub fn cobro(&self, item: PedidoItemId, total: i64, pagado: i64) {
        let saldo = (total - pagado).max(0);
        let estado = if saldo == 0 {
            "pagado"
        } else if pagado > 0 {
            "parcial"
        } else {
            "pendiente"
        };
        self.estado().cobros.insert(
            item,
            CobroLeido {
                item,
                pedido: eventos_api::PedidoId::desde(item.valor()),
                moneda: Moneda::Pen,
                total_centavos: total,
                pagado_centavos: pagado,
                saldo_centavos: saldo,
                estado: estado.into(),
                etapa: if saldo == 0 { "cobrado" } else { "por_enviar" }.into(),
                enlace_enviado: false,
                excepcion: None,
                pagos: Vec::new(),
            },
        );
    }

    /// Cambia lo que ventas diría de un cobro (la excepción, los pagos…) sin tocar el resto.
    pub fn con_cobro(&self, item: PedidoItemId, cambio: impl FnOnce(&mut CobroLeido)) {
        if let Some(c) = self.estado().cobros.get_mut(&item) {
            cambio(c);
        }
    }

    /// Cuántas filas de auditoría se anotaron con ese texto al comienzo.
    pub fn auditoria_con(&self, prefijo: &str) -> usize {
        self.estado()
            .auditoria
            .iter()
            .filter(|a| a.starts_with(prefijo))
            .count()
    }
}

/// El actor de una empresa con esos permisos.
pub fn actor(empresa: EmpresaId, usuario: u128, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(uuid(usuario))),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: "Rol".into(),
            permisos: permisos.to_vec(),
            marcas: None,
            activa: true,
        }],
    }
}

/// El mensaje de WhatsApp de prueba.
pub fn mensaje(n: u128) -> MensajeId {
    MensajeId::desde(uuid(n))
}
