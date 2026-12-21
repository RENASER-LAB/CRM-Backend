//! Dobles en memoria con el mismo contrato que PostgreSQL (LSP): lo ajeno (de otro asesor, para quien no ve todo) no existe,
//! la versión sube solo si algo cambia, la primera interacción de una persona marca `atendido_en`, cada cambio anota su acción
//! y las lecturas devuelven lo que se les cargó, anotando con qué alcance se pidieron. Solo para pruebas: si el candado se
//! envenena, la prueba debe caerse.
#![allow(clippy::unwrap_used, dead_code)]

use kernel::{
    ActorTipo, Autor, ContactoId, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, OportunidadId, TareaId,
    UsuarioId, Version,
};
use seguimiento_application::ports::outbound::{
    BandejaLeida, CambioDeAsesor, ConsultaAsesores, ConsultaEmpresa, ConsultaEquipo, ConsultaMarca,
    CriterioBandeja, CriterioKanban, ErrorContacto, ErrorGuardar, EstadoEmpresa, FichaLeida,
    GuardarInteraccion, GuardarOportunidad, GuardarTarea, InteraccionGuardada, LeerBandeja, LeerContactos,
    LeerFicha, LeerIndicadores, LeerKanban, LeerMarcasVisibles, LeerTareasDeHoy, MiembroDelEquipo, Momento,
    MovimientoDeEtapa, OportunidadGuardada, Reloj, ResolverContacto, TareaGuardada, TareaHecha,
    ZONA_POR_DEFECTO,
};
use seguimiento_application::{
    Alcance, ColumnaVista, ContactoVista, RendimientoVista, ResumenVista, TareaDeHoyVista,
};
use seguimiento_domain::{Etapa, NuevaInteraccion, NuevaOportunidad, Oportunidad};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

/// Una anotación de «auditoría»: la acción, quién la originó y la persona.
pub type Anotacion = (&'static str, ActorTipo, Option<UsuarioId>);

/// El reloj fijo de las pruebas: siempre la misma hora.
#[derive(Clone, Copy)]
pub struct RelojFijo(pub OffsetDateTime);

impl Reloj for RelojFijo {
    fn ahora(&self) -> OffsetDateTime {
        self.0
    }
}

/// Las empresas que conocen las pruebas y su estado.
#[derive(Clone, Default)]
pub struct Empresas {
    pub estados: HashMap<EmpresaId, EstadoEmpresa>,
    /// La zona horaria de las que tienen una distinta de la de por defecto.
    pub zonas: HashMap<EmpresaId, String>,
    /// Las marcas que tiene cada empresa (activas o archivadas); una empresa que no está aquí no tiene ninguna.
    pub marcas: HashMap<EmpresaId, std::collections::HashSet<MarcaId>>,
}

impl ConsultaMarca for Empresas {
    /// Como `empresas`: solo las marcas de ESA empresa; la de otra empresa o inexistente no existe.
    async fn existe(&self, empresa: EmpresaId, marca: MarcaId) -> Result<bool, ErrorAlmacen> {
        Ok(self.marcas.get(&empresa).is_some_and(|m| m.contains(&marca)))
    }
}

impl ConsultaEmpresa for Empresas {
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(self.estados.get(&empresa).copied())
    }

    async fn zona_horaria(&self, empresa: EmpresaId) -> Result<String, ErrorAlmacen> {
        Ok(self
            .zonas
            .get(&empresa)
            .cloned()
            .unwrap_or_else(|| ZONA_POR_DEFECTO.to_owned()))
    }
}

/// Las personas con la membresía activa en cada empresa.
#[derive(Clone, Default)]
pub struct Personas(pub std::collections::HashSet<(EmpresaId, UsuarioId)>);

impl ConsultaAsesores for Personas {
    async fn esta_activo(&self, empresa: EmpresaId, persona: UsuarioId) -> Result<bool, ErrorAlmacen> {
        Ok(self.0.contains(&(empresa, persona)))
    }
}

impl ConsultaEquipo for Personas {
    async fn que_manejan(&self, empresa: EmpresaId) -> Result<Vec<MiembroDelEquipo>, ErrorAlmacen> {
        let mut equipo: Vec<_> = self
            .0
            .iter()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, p)| MiembroDelEquipo {
                id: *p,
                nombre: format!("Persona {}", p.valor().as_u128() & 0xff),
            })
            .collect();
        equipo.sort_by_key(|m| m.id);
        Ok(equipo)
    }
}

/// Las marcas que ve cada persona (spec 028): sin asignación, todas, como quien no tiene marcas asignadas. Cuenta las preguntas.
#[derive(Clone, Default)]
pub struct Marcas {
    visibles: Arc<Mutex<HashMap<UsuarioId, MarcasVisibles>>>,
    preguntas: Arc<Mutex<u32>>,
    cae: Arc<Mutex<bool>>,
}

impl Marcas {
    /// Esta persona ve solo estas marcas (las que le asignó el Administrador).
    pub fn ve_solo(&self, persona: UsuarioId, marcas: &[MarcaId]) {
        self.visibles
            .lock()
            .unwrap()
            .insert(persona, MarcasVisibles::Solo(marcas.to_vec()));
    }

    /// Cuántas veces se preguntó qué marcas ve alguien.
    pub fn preguntas(&self) -> u32 {
        *self.preguntas.lock().unwrap()
    }

    /// Desde ahora, preguntar por las marcas falla.
    pub fn caer(&self) {
        *self.cae.lock().unwrap() = true;
    }
}

impl LeerMarcasVisibles for Marcas {
    async fn marcas_visibles(
        &self,
        _: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        if *self.cae.lock().unwrap() {
            return Err(ErrorAlmacen::NoDisponible);
        }
        *self.preguntas.lock().unwrap() += 1;
        Ok(self
            .visibles
            .lock()
            .unwrap()
            .get(&usuario)
            .cloned()
            .unwrap_or(MarcasVisibles::Todas))
    }
}

#[derive(Default)]
struct EstadoContactos {
    /// teléfono → contacto, por empresa.
    por_telefono: HashMap<(EmpresaId, String), ContactoVista>,
    siguiente: u128,
    pedidos_de_resumenes: Vec<Vec<ContactoId>>,
}

/// El módulo de contactos de mentira: un teléfono es un contacto por empresa.
#[derive(Clone, Default)]
pub struct Contactos {
    estado: Arc<Mutex<EstadoContactos>>,
}

impl Contactos {
    /// Cuántos contactos distintos hay en la empresa.
    pub fn cuantos(&self, empresa: EmpresaId) -> usize {
        let e = self.estado.lock().unwrap();
        e.por_telefono.keys().filter(|(x, _)| *x == empresa).count()
    }

    /// Le pone nombre a un contacto, como lo haría contactos.
    pub fn nombrar(&self, empresa: EmpresaId, telefono: &str, nombre: &str) {
        let mut e = self.estado.lock().unwrap();
        e.por_telefono
            .get_mut(&(empresa, telefono.to_owned()))
            .unwrap()
            .nombre = Some(nombre.to_owned());
    }

    /// Cada lote de ids que se pidió con `resumenes`.
    pub fn pedidos_de_resumenes(&self) -> Vec<Vec<ContactoId>> {
        self.estado.lock().unwrap().pedidos_de_resumenes.clone()
    }
}

impl ResolverContacto for Contactos {
    async fn buscar_o_crear_por_telefono(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> Result<ContactoVista, ErrorContacto> {
        let valido = telefono
            .strip_prefix('+')
            .is_some_and(|d| (8..=15).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit()));
        if !valido {
            return Err(ErrorContacto::TelefonoInvalido);
        }
        let mut e = self.estado.lock().unwrap();
        e.siguiente += 1;
        let id = ContactoId::desde(Uuid::from_u128(0xc000 + e.siguiente));
        let c = e
            .por_telefono
            .entry((empresa, telefono.to_owned()))
            .or_insert_with(|| ContactoVista {
                id,
                nombre: None,
                telefono: Some(telefono.to_owned()),
                correo: None,
            });
        Ok(c.clone())
    }
}

impl LeerContactos for Contactos {
    async fn resumenes(
        &self,
        empresa: EmpresaId,
        ids: &[ContactoId],
    ) -> Result<Vec<ContactoVista>, ErrorAlmacen> {
        let mut e = self.estado.lock().unwrap();
        e.pedidos_de_resumenes.push(ids.to_vec());
        Ok(e.por_telefono
            .iter()
            .filter(|((x, _), c)| *x == empresa && ids.contains(&c.id))
            .map(|(_, c)| c.clone())
            .collect())
    }
}

/// Una llamada de lectura: con qué alcance se pidió.
#[derive(Debug, Clone, PartialEq)]
pub struct Lectura {
    pub que: &'static str,
    pub alcance: Alcance,
    /// Las marcas que veía quien pidió.
    pub marcas: MarcasVisibles,
    /// La zona horaria con que se pidió contar «hoy».
    pub zona: String,
}

#[derive(Default)]
struct EstadoAlmacen {
    oportunidades: Vec<(EmpresaId, Oportunidad)>,
    tareas: Vec<(OportunidadId, TareaGuardada)>,
    anotaciones: Vec<Anotacion>,
    contador: u128,
    interacciones: Vec<(OportunidadId, &'static str, String, bool)>,
    lecturas: Vec<Lectura>,
    criterios: Vec<CriterioBandeja>,
    bandeja: Option<BandejaLeida>,
    columnas: Vec<ColumnaVista>,
    ficha: Option<FichaLeida>,
    tareas_de_hoy: Vec<TareaDeHoyVista>,
    resumen: Option<ResumenVista>,
    rendimiento: Vec<RendimientoVista>,
}

/// Un solo almacén que cumple los puertos de los dos lados. Se clona para dar el mismo estado a los comandos y a las
/// consultas, como lo hace la misma base en producción.
#[derive(Default, Clone)]
pub struct Almacen {
    estado: Arc<Mutex<EstadoAlmacen>>,
}

impl Almacen {
    pub fn anotaciones(&self) -> Vec<Anotacion> {
        self.estado.lock().unwrap().anotaciones.clone()
    }

    pub fn lecturas(&self) -> Vec<Lectura> {
        self.estado.lock().unwrap().lecturas.clone()
    }

    pub fn criterios(&self) -> Vec<CriterioBandeja> {
        self.estado.lock().unwrap().criterios.clone()
    }

    pub fn oportunidades(&self, empresa: EmpresaId) -> Vec<Oportunidad> {
        let e = self.estado.lock().unwrap();
        e.oportunidades
            .iter()
            .filter(|(x, _)| *x == empresa)
            .map(|(_, o)| o.clone())
            .collect()
    }

    pub fn tareas_de(&self, oportunidad: OportunidadId) -> Vec<TareaGuardada> {
        let e = self.estado.lock().unwrap();
        e.tareas
            .iter()
            .filter(|(o, _)| *o == oportunidad)
            .map(|(_, t)| t.clone())
            .collect()
    }

    /// Las interacciones guardadas: oportunidad, autor, texto y si marcaron la atención.
    pub fn interacciones(&self) -> Vec<(OportunidadId, &'static str, String, bool)> {
        self.estado.lock().unwrap().interacciones.clone()
    }

    /// Carga lo que devolverán las lecturas.
    pub fn cargar_bandeja(&self, b: BandejaLeida) {
        self.estado.lock().unwrap().bandeja = Some(b);
    }

    pub fn cargar_columnas(&self, c: Vec<ColumnaVista>) {
        self.estado.lock().unwrap().columnas = c;
    }

    pub fn cargar_ficha(&self, f: FichaLeida) {
        self.estado.lock().unwrap().ficha = Some(f);
    }

    pub fn cargar_tareas_de_hoy(&self, t: Vec<TareaDeHoyVista>) {
        self.estado.lock().unwrap().tareas_de_hoy = t;
    }

    pub fn cargar_indicadores(&self, resumen: ResumenVista, rendimiento: Vec<RendimientoVista>) {
        let mut e = self.estado.lock().unwrap();
        e.resumen = Some(resumen);
        e.rendimiento = rendimiento;
    }
}

impl EstadoAlmacen {
    fn id(&mut self) -> Uuid {
        self.contador += 1;
        Uuid::from_u128(0xa000 + self.contador)
    }

    fn anotar(&mut self, autor: &Autor, accion: &'static str) {
        self.anotaciones.push((accion, autor.tipo(), autor.usuario()));
    }

    /// La oportunidad de la empresa si existe y la ven ese alcance y esas marcas: lo ajeno y lo de otra marca no existe.
    fn buscar(
        &mut self,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        id: OportunidadId,
    ) -> Option<&mut Oportunidad> {
        self.oportunidades
            .iter_mut()
            .filter(|(e, _)| *e == empresa)
            .map(|(_, o)| o)
            .find(|o| {
                o.id == id
                    && marcas.permite(o.marca)
                    && alcance.persona().is_none_or(|p| {
                        o.asesor == Some(p) || (alcance.incluye_libres() && o.asesor.is_none())
                    })
            })
    }
}

impl GuardarOportunidad for Almacen {
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        _alcance: Alcance,
        nueva: &NuevaOportunidad,
    ) -> Result<OportunidadGuardada, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let id = OportunidadId::desde(e.id());
        let o = Oportunidad {
            id,
            contacto: nueva.contacto,
            marca: nueva.marca,
            asesor: nueva.asesor,
            etapa: Etapa::Nuevo,
            motivo_perdida: None,
            atendido_en: None,
            version: Version(1),
            creado_en: nueva.ingreso,
        };
        let mut tareas = Vec::new();
        for t in &nueva.tareas {
            let g = TareaGuardada {
                id: TareaId::desde(e.id()),
                paso_cadencia: Some(t.paso.dia),
                canal: t.paso.canal,
                texto: t.paso.texto.to_owned(),
                vence_en: t.vence_en,
                hecha_en: None,
            };
            e.tareas.push((id, g.clone()));
            tareas.push(g);
        }
        e.oportunidades.push((empresa, o.clone()));
        e.anotar(autor, "crear");
        Ok(OportunidadGuardada {
            oportunidad: o,
            tareas,
        })
    }

    async fn mover_de_etapa(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        movimiento: MovimientoDeEtapa<'_>,
    ) -> Result<Oportunidad, ErrorGuardar> {
        let MovimientoDeEtapa { cambio, version, .. } = movimiento;
        let mut e = self.estado.lock().unwrap();
        let o = e
            .buscar(empresa, alcance, marcas, oportunidad)
            .ok_or(ErrorGuardar::NoExiste)?;
        if o.version != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        let motivo = cambio.motivo().map(str::to_owned);
        let cambia = o.etapa != cambio.etapa() || o.motivo_perdida != motivo;
        if cambia {
            o.etapa = cambio.etapa();
            o.motivo_perdida = motivo;
            o.version = Version(o.version.0 + 1);
        }
        let devuelta = o.clone();
        if cambia {
            e.anotar(autor, "cambiar_etapa");
        }
        Ok(devuelta)
    }

    async fn cambiar_asesor(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        cambio: CambioDeAsesor,
    ) -> Result<Oportunidad, ErrorGuardar> {
        let CambioDeAsesor {
            asesor,
            marcas_del_asesor,
            version,
        } = cambio;
        let mut e = self.estado.lock().unwrap();
        let o = e
            .buscar(empresa, alcance, marcas, oportunidad)
            .ok_or(ErrorGuardar::NoExiste)?;
        // Como el `UPDATE`: el asesor nuevo tiene que ver la marca de la oportunidad (antes que la versión).
        if !marcas_del_asesor.permite(o.marca) {
            return Err(ErrorGuardar::AsesorNoVeLaMarca);
        }
        if o.version != version {
            return Err(ErrorGuardar::ConflictoVersion);
        }
        let cambia = o.asesor != asesor;
        if cambia {
            o.asesor = asesor;
            o.version = Version(o.version.0 + 1);
        }
        let devuelta = o.clone();
        if cambia {
            e.anotar(autor, "cambiar_asesor");
        }
        Ok(devuelta)
    }
}

impl GuardarTarea for Almacen {
    async fn marcar_hecha(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        tarea: TareaId,
        ahora: OffsetDateTime,
    ) -> Result<TareaHecha, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let (oportunidad, _) = e
            .tareas
            .iter()
            .find(|(_, t)| t.id == tarea)
            .map(|(o, t)| (*o, t.clone()))
            .ok_or(ErrorGuardar::NoExiste)?;
        e.buscar(empresa, alcance, marcas, oportunidad)
            .ok_or(ErrorGuardar::NoExiste)?;
        let mut cambio = false;
        for (o, t) in &mut e.tareas {
            if *o == oportunidad && t.id == tarea && t.hecha_en.is_none() {
                t.hecha_en = Some(ahora);
                cambio = true;
            }
        }
        if cambio {
            e.anotar(autor, "hacer_tarea");
        }
        let hechas = e
            .tareas
            .iter()
            .filter(|(o, t)| *o == oportunidad && t.paso_cadencia.is_some() && t.hecha_en.is_some())
            .count();
        let tarea = e
            .tareas
            .iter()
            .find(|(_, t)| t.id == tarea)
            .map(|(_, t)| t.clone())
            .unwrap();
        Ok(TareaHecha {
            tarea,
            oportunidad,
            intentos: i64::try_from(hechas).unwrap(),
        })
    }
}

impl GuardarInteraccion for Almacen {
    async fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        nueva: &NuevaInteraccion,
        ahora: OffsetDateTime,
    ) -> Result<InteraccionGuardada, ErrorGuardar> {
        let mut e = self.estado.lock().unwrap();
        let o = e
            .buscar(empresa, alcance, marcas, nueva.oportunidad)
            .ok_or(ErrorGuardar::NoExiste)?;
        let marca = nueva.marca_atencion() && o.atendido_en.is_none();
        if marca {
            o.atendido_en = Some(ahora);
        }
        e.interacciones.push((
            nueva.oportunidad,
            nueva.autor.como_texto(),
            nueva.texto.como_texto().to_owned(),
            marca,
        ));
        e.anotar(autor, "registrar");
        if marca {
            e.anotar(autor, "atender");
        }
        Ok(InteraccionGuardada {
            creado_en: ahora,
            marco_atencion: marca,
        })
    }
}

impl LeerBandeja for Almacen {
    async fn bandeja(
        &self,
        _: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        criterio: CriterioBandeja,
        momento: Momento<'_>,
    ) -> Result<BandejaLeida, ErrorAlmacen> {
        let mut e = self.estado.lock().unwrap();
        e.lecturas.push(Lectura {
            que: "bandeja",
            alcance,
            marcas: marcas.clone(),
            zona: momento.zona.to_owned(),
        });
        e.criterios.push(criterio);
        Ok(e.bandeja.clone().unwrap())
    }
}

impl LeerKanban for Almacen {
    async fn kanban(
        &self,
        _: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        _: CriterioKanban,
        momento: Momento<'_>,
    ) -> Result<Vec<ColumnaVista>, ErrorAlmacen> {
        let mut e = self.estado.lock().unwrap();
        e.lecturas.push(Lectura {
            que: "kanban",
            alcance,
            marcas: marcas.clone(),
            zona: momento.zona.to_owned(),
        });
        Ok(e.columnas.clone())
    }
}

impl LeerFicha for Almacen {
    async fn ficha(
        &self,
        _: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        oportunidad: OportunidadId,
        momento: Momento<'_>,
    ) -> Result<Option<FichaLeida>, ErrorAlmacen> {
        let mut e = self.estado.lock().unwrap();
        e.lecturas.push(Lectura {
            que: "ficha",
            alcance,
            marcas: marcas.clone(),
            zona: momento.zona.to_owned(),
        });
        Ok(e.ficha.clone().filter(|f| f.id == oportunidad))
    }
}

impl LeerTareasDeHoy for Almacen {
    async fn tareas_de_hoy(
        &self,
        _: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> Result<Vec<TareaDeHoyVista>, ErrorAlmacen> {
        let mut e = self.estado.lock().unwrap();
        e.lecturas.push(Lectura {
            que: "tareas_de_hoy",
            alcance,
            marcas: marcas.clone(),
            zona: momento.zona.to_owned(),
        });
        Ok(e.tareas_de_hoy.clone())
    }
}

impl LeerIndicadores for Almacen {
    async fn resumen(
        &self,
        _: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> Result<ResumenVista, ErrorAlmacen> {
        let mut e = self.estado.lock().unwrap();
        e.lecturas.push(Lectura {
            que: "resumen",
            alcance,
            marcas: marcas.clone(),
            zona: momento.zona.to_owned(),
        });
        Ok(e.resumen.unwrap())
    }

    async fn rendimiento(
        &self,
        _: EmpresaId,
        alcance: Alcance,
        marcas: &MarcasVisibles,
        momento: Momento<'_>,
    ) -> Result<Vec<RendimientoVista>, ErrorAlmacen> {
        let mut e = self.estado.lock().unwrap();
        e.lecturas.push(Lectura {
            que: "rendimiento",
            alcance,
            marcas: marcas.clone(),
            zona: momento.zona.to_owned(),
        });
        Ok(e.rendimiento.clone())
    }
}
