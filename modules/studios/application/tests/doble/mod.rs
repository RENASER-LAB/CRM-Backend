//! Dobles en memoria de todos los puertos de Studios para probar los casos de uso sin base ni red. Un solo `Mundo` guarda
//! producciones, materiales, transcripciones, planes y auditoría; los pasos lentos (transcribir, planear, montar, controlar)
//! son programables y cuentan sus llamadas. Cumplen el mismo contrato que los adaptadores de PostgreSQL (Liskov).
#![allow(dead_code, clippy::unwrap_used)]

use kernel::{Actor, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, Membresia, Permiso, UsuarioId};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use studios_application::ports::outbound::*;
use studios_domain::{
    Corte, DatosMaterial, DatosProduccion, Estado, Formato, Material, Modo, Palabra, PerfilMarca,
    PlanEdicion, Produccion, RutaRelativa,
};
use time::OffsetDateTime;
use uuid::Uuid;

pub const EMPRESA: Uuid = Uuid::from_u128(0xE1);
pub const MARCA: Uuid = Uuid::from_u128(0xA1);
pub const OTRA_MARCA: Uuid = Uuid::from_u128(0xA2);
pub const PERSONA: Uuid = Uuid::from_u128(0xB1);
pub const MATERIAL: Uuid = Uuid::from_u128(0xC1);

/// La empresa de las pruebas.
pub fn empresa() -> EmpresaId {
    EmpresaId::desde(EMPRESA)
}

/// La marca de las pruebas.
pub fn marca() -> MarcaId {
    MarcaId::desde(MARCA)
}

/// Un actor de la empresa con justo esos permisos.
pub fn actor(permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(PERSONA)),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: empresa(),
            rol: "Prueba".into(),
            permisos: permisos.to_vec(),
            // Un actor armado a mano: sin las marcas leídas, así que se pregunta por ellas a `LeerMarcasVisibles`.
            marcas: None,
            activa: true,
        }],
    }
}

/// Una hora fija (día 10 desde la época).
pub fn hora() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + time::Duration::days(10)
}

/// Lo que guarda el mundo.
#[derive(Default)]
pub struct Datos {
    pub producciones: Vec<Produccion>,
    pub materiales: Vec<Material>,
    pub transcripciones: HashMap<Uuid, Vec<Palabra>>,
    pub planes: Vec<(Uuid, u16, PlanGuardado)>,
    pub perfiles: HashMap<Uuid, (PerfilMarca, i32)>,
    pub auditoria: Vec<DatosAuditoria>,
    pub revisiones: Vec<NuevaRevision>,
    pub ahora: Option<OffsetDateTime>,
    pub siguiente_id: u128,
    /// Marcas que ve la persona; `None` = todas.
    pub marcas_visibles: Option<Vec<Uuid>>,
    pub archivadas: Vec<Uuid>,
    pub transcripciones_hechas: u32,
    pub perdidas: bool,
    /// Hasta cuándo es de su trabajador cada producción tomada (el arriendo) y hasta cuándo espera cada una sin cupo de IA.
    pub arriendos: HashMap<Uuid, OffsetDateTime>,
    pub esperas: HashMap<Uuid, OffsetDateTime>,
}

/// El mundo compartido: clonarlo da otra mano sobre los mismos datos.
#[derive(Clone, Default)]
pub struct Mundo(pub Arc<Mutex<Datos>>);

impl Mundo {
    /// Un mundo con un material con permiso de uso vigente, listo para pedir.
    pub fn con_material() -> Self {
        let m = Self::default();
        m.agregar_material(MATERIAL, true, None, 60_000);
        m
    }

    /// Agrega un material de la marca de pruebas.
    pub fn agregar_material(&self, id: Uuid, permiso: bool, vence: Option<OffsetDateTime>, duracion_ms: u32) {
        let material = Material::nuevo(DatosMaterial {
            id,
            empresa: empresa(),
            marca: marca(),
            ruta: RutaRelativa::nueva(&format!("curso/{id}.mp4")).unwrap(),
            huella: format!("{:064x}", id.as_u128()),
            duracion_ms,
            con_permiso_uso: permiso,
            permiso_vence_en: vence,
            registrado_por: PERSONA,
        })
        .unwrap();
        self.0.lock().unwrap().materiales.push(material);
    }

    /// Cambia el permiso de uso de un material ya registrado (por ejemplo, para que venza).
    pub fn cambiar_permiso(&self, id: Uuid, permiso: bool, vence: Option<OffsetDateTime>) {
        let mut d = self.0.lock().unwrap();
        let i = d.materiales.iter().position(|m| m.id() == id).unwrap();
        let v = &d.materiales[i];
        let nuevo = Material::restaurar(DatosMaterial {
            id,
            empresa: v.empresa(),
            marca: v.marca(),
            ruta: v.ruta().clone(),
            huella: v.huella().to_owned(),
            duracion_ms: v.duracion_ms(),
            con_permiso_uso: permiso,
            permiso_vence_en: vence,
            registrado_por: v.registrado_por(),
        });
        d.materiales[i] = nuevo;
    }

    /// Una producción pendiente ya guardada, con el material de pruebas.
    pub fn producir(&self, orden: &str, duracion_ms: u32) -> Uuid {
        let id = self.nuevo();
        let p = Produccion::nueva(DatosProduccion {
            id,
            empresa: empresa(),
            marca: marca(),
            solicitante: PERSONA,
            modo: Modo::Reels,
            formato: Formato::Vertical,
            orden: orden.into(),
            duracion_ms,
            presupuesto_tokens: None,
            clave: format!("clave-{id}"),
            materiales: vec![MATERIAL],
            ahora: hora(),
        })
        .unwrap();
        self.0.lock().unwrap().producciones.push(p);
        id
    }

    /// Una producción pendiente con ese presupuesto de tokens de IA.
    pub fn producir_con_presupuesto(&self, tokens: u64) -> Uuid {
        let id = self.producir("orden", 30_000);
        let mut g = self.produccion(id).guardada().clone();
        g.datos.presupuesto_tokens = Some(tokens);
        self.0
            .lock()
            .unwrap()
            .producciones
            .iter_mut()
            .filter(|p| p.id() == id)
            .for_each(|p| *p = Produccion::restaurar(g.clone()));
        id
    }

    /// Una producción pendiente con DOS materiales (el de pruebas y otro sin transcribir).
    pub fn producir_con_dos_materiales(&self) -> Uuid {
        let segundo = Uuid::from_u128(0xC2);
        self.agregar_material(segundo, true, None, 60_000);
        let id = self.producir("orden", 30_000);
        let mut g = self.produccion(id).guardada().clone();
        g.datos.materiales = vec![MATERIAL, segundo];
        self.0
            .lock()
            .unwrap()
            .producciones
            .iter_mut()
            .filter(|p| p.id() == id)
            .for_each(|p| *p = Produccion::restaurar(g.clone()));
        id
    }

    /// La producción guardada.
    pub fn produccion(&self, id: Uuid) -> Produccion {
        self.0
            .lock()
            .unwrap()
            .producciones
            .iter()
            .find(|p| p.id() == id)
            .cloned()
            .unwrap()
    }

    /// Cuántas filas de auditoría hay con esa acción.
    pub fn auditorias(&self, accion: &str) -> usize {
        self.0
            .lock()
            .unwrap()
            .auditoria
            .iter()
            .filter(|a| a.accion == accion)
            .count()
    }
}

impl Reloj for Mundo {
    fn ahora(&self) -> OffsetDateTime {
        self.0.lock().unwrap().ahora.unwrap_or_else(hora)
    }
}

impl NuevoId for Mundo {
    fn nuevo(&self) -> Uuid {
        let mut d = self.0.lock().unwrap();
        d.siguiente_id += 1;
        Uuid::from_u128(0x1000 + d.siguiente_id)
    }
}

impl EstadoDeEmpresa for Mundo {
    async fn esta_activa(&self, e: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok((e == empresa()).then_some(true))
    }
}

impl LeerMarca for Mundo {
    async fn marca_activa(&self, e: EmpresaId, m: MarcaId) -> Result<Option<bool>, ErrorAlmacen> {
        let d = self.0.lock().unwrap();
        let existe = e == empresa() && [MARCA, OTRA_MARCA].contains(&m.valor());
        Ok(existe.then(|| !d.archivadas.contains(&m.valor())))
    }
}

impl LeerMarcasVisibles for Mundo {
    async fn marcas_visibles(&self, _: EmpresaId, _: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
        Ok(match &self.0.lock().unwrap().marcas_visibles {
            None => MarcasVisibles::Todas,
            Some(v) => MarcasVisibles::Solo(v.iter().map(|u| MarcaId::desde(*u)).collect()),
        })
    }
}

impl EscribirProducciones for Mundo {
    async fn crear(&self, p: &Produccion, a: &DatosAuditoria) -> Result<Creada, ErrorAlmacen> {
        let mut d = self.0.lock().unwrap();
        let clave = &p.guardada().datos.clave;
        if let Some(x) = d.producciones.iter().find(|x| {
            &x.guardada().datos.clave == clave
                && x.empresa() == p.empresa()
                && x.solicitante() == p.solicitante()
        }) {
            return Ok(if x.es_el_mismo_pedido(p) {
                Creada::Repetida {
                    id: x.id(),
                    estado: x.estado(),
                }
            } else {
                Creada::Distinta
            });
        }
        d.producciones.push(p.clone());
        d.auditoria.push(a.clone());
        Ok(Creada::Nueva(p.id()))
    }

    async fn cambiar(
        &self,
        p: &Produccion,
        leida: i32,
        r: Option<&NuevaRevision>,
        a: &DatosAuditoria,
    ) -> Result<Cambio, ErrorAlmacen> {
        let mut d = self.0.lock().unwrap();
        let i = d.producciones.iter().position(|x| x.id() == p.id()).unwrap();
        if d.producciones[i].version() != leida {
            return Ok(Cambio::Conflicto);
        }
        let mut g = p.guardada().clone();
        g.version = leida + 1;
        d.producciones[i] = Produccion::restaurar(g);
        d.auditoria.push(a.clone());
        d.revisiones.extend(r.cloned());
        Ok(Cambio::Hecho)
    }
}

impl BuscarProduccion for Mundo {
    async fn buscar(&self, e: EmpresaId, id: Uuid) -> Result<Option<Produccion>, ErrorAlmacen> {
        let d = self.0.lock().unwrap();
        Ok(d.producciones
            .iter()
            .find(|p| p.id() == id && p.empresa() == e)
            .cloned())
    }
}

impl Materiales for Mundo {
    async fn registrar(&self, m: &Material, a: &DatosAuditoria) -> Result<Registrado, ErrorAlmacen> {
        let mut d = self.0.lock().unwrap();
        if let Some(x) = d
            .materiales
            .iter()
            .find(|x| x.huella() == m.huella() && x.empresa() == m.empresa())
        {
            return Ok(if x.marca() == m.marca() {
                Registrado::YaExistia(x.id())
            } else {
                Registrado::EnOtraMarca
            });
        }
        d.materiales.push(m.clone());
        d.auditoria.push(a.clone());
        Ok(Registrado::Nuevo)
    }

    async fn por_ids(&self, e: EmpresaId, ids: &[Uuid]) -> Result<Vec<Material>, ErrorAlmacen> {
        let d = self.0.lock().unwrap();
        Ok(d.materiales
            .iter()
            .filter(|m| m.empresa() == e && ids.contains(&m.id()))
            .cloned()
            .collect())
    }
}

impl Transcripciones for Mundo {
    async fn de_material(&self, _: EmpresaId, m: Uuid) -> Result<Option<Vec<Palabra>>, ErrorAlmacen> {
        Ok(self.0.lock().unwrap().transcripciones.get(&m).cloned())
    }

    async fn guardar(&self, _: EmpresaId, m: Uuid, p: &[Palabra]) -> Result<(), ErrorAlmacen> {
        self.0
            .lock()
            .unwrap()
            .transcripciones
            .entry(m)
            .or_insert_with(|| p.to_vec());
        Ok(())
    }
}

impl Planes for Mundo {
    async fn guardar(
        &self,
        _: EmpresaId,
        produccion: Uuid,
        plan: &PlanGuardado,
    ) -> Result<u16, ErrorAlmacen> {
        let mut d = self.0.lock().unwrap();
        let n = d.planes.iter().filter(|(p, _, _)| *p == produccion).count() as u16 + 1;
        d.planes.push((produccion, n, plan.clone()));
        Ok(n)
    }

    async fn ultimo(
        &self,
        _: EmpresaId,
        produccion: Uuid,
    ) -> Result<Option<(u16, PlanGuardado)>, ErrorAlmacen> {
        let d = self.0.lock().unwrap();
        Ok(d.planes
            .iter()
            .rev()
            .find(|(p, _, g)| *p == produccion && g.resultado == "plan_aprobado")
            .map(|(_, n, g)| (*n, g.clone())))
    }
}

impl GuardarPerfil for Mundo {
    async fn guardar(
        &self,
        _: EmpresaId,
        m: MarcaId,
        perfil: &PerfilMarca,
        leida: i32,
        _: &DatosAuditoria,
    ) -> Result<Cambio, ErrorAlmacen> {
        let mut d = self.0.lock().unwrap();
        let actual = d.perfiles.get(&m.valor()).map_or(0, |(_, v)| *v);
        if actual != leida {
            return Ok(Cambio::Conflicto);
        }
        d.perfiles.insert(m.valor(), (perfil.clone(), actual + 1));
        Ok(Cambio::Hecho)
    }

    async fn leer(&self, _: EmpresaId, m: MarcaId) -> Result<(PerfilMarca, i32), ErrorAlmacen> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .perfiles
            .get(&m.valor())
            .cloned()
            .unwrap_or_default())
    }
}

impl ColaProducciones for Mundo {
    /// Como la de PostgreSQL: toma una pendiente cuya espera ya pasó, o una procesando con el arriendo vencido (se retoma).
    async fn tomar_siguiente(
        &self,
        ahora: OffsetDateTime,
        arriendo_hasta: OffsetDateTime,
    ) -> Result<Option<Produccion>, ErrorAlmacen> {
        Ok(self.tomar(ahora, arriendo_hasta))
    }

    async fn guardar_avance(
        &self,
        p: &Produccion,
        arriendo: Arriendo,
        a: Option<&DatosAuditoria>,
    ) -> Result<bool, ErrorAlmacen> {
        Ok(self.avance(p, arriendo, a))
    }
}

impl Mundo {
    /// La toma de la cola, síncrona para poder pedirla desde un gancho de prueba: otro trabajador.
    pub fn tomar(&self, ahora: OffsetDateTime, arriendo_hasta: OffsetDateTime) -> Option<Produccion> {
        let mut d = self.0.lock().unwrap();
        let i = d.producciones.iter().position(|p| {
            let espera_ok = d.esperas.get(&p.id()).is_none_or(|h| *h <= ahora);
            let arriendo_vencido = d.arriendos.get(&p.id()).is_none_or(|h| *h < ahora);
            (p.estado() == Estado::Pendiente && espera_ok)
                || (p.estado() == Estado::Procesando && arriendo_vencido)
        })?;
        let mut g = d.producciones[i].guardada().clone();
        g.estado = Estado::Procesando;
        g.intento += 1;
        g.iniciado_en = g.iniciado_en.or(Some(ahora));
        let id = g.datos.id;
        d.producciones[i] = Produccion::restaurar(g.clone());
        d.esperas.remove(&id);
        d.arriendos.insert(id, arriendo_hasta);
        Some(Produccion::restaurar(g))
    }

    /// El guardado del avance de la cola; `false` si la producción ya no es de ese intento.
    fn avance(&self, p: &Produccion, arriendo: Arriendo, a: Option<&DatosAuditoria>) -> bool {
        let mut d = self.0.lock().unwrap();
        let i = d.producciones.iter().position(|x| x.id() == p.id()).unwrap();
        let actual = &d.producciones[i];
        if d.perdidas || actual.estado() != Estado::Procesando || actual.intento() != p.intento() {
            return false;
        }
        let mut g = p.guardada().clone();
        g.version += 1;
        d.producciones[i] = Produccion::restaurar(g);
        d.auditoria.extend(a.cloned());
        match arriendo {
            Arriendo::Renovar(h) => {
                d.arriendos.insert(p.id(), h);
            }
            Arriendo::Soltar => {
                d.arriendos.remove(&p.id());
            }
            Arriendo::Esperar(h) => {
                d.arriendos.remove(&p.id());
                d.esperas.insert(p.id(), h);
            }
        }
        true
    }
}

impl Carpetas for Mundo {
    async fn material(&self, _: EmpresaId, ruta: &RutaRelativa) -> Result<PathBuf, ErrorRuta> {
        if ruta.como_texto().contains("fuera") {
            return Err(ErrorRuta::Fuera);
        }
        Ok(PathBuf::from("/entrada").join(ruta.como_texto()))
    }

    async fn destino(&self, e: EmpresaId, p: Uuid, n: u16) -> (PathBuf, String) {
        let rel = format!("{e}/{p}/{n}.mp4");
        (PathBuf::from("/salida").join(&rel), rel)
    }

    async fn leer_video(&self, relativa: &str) -> Result<Vec<u8>, ErrorRuta> {
        if relativa.contains("grande") {
            return Err(ErrorRuta::DemasiadoGrande);
        }
        Ok(relativa.as_bytes().to_vec())
    }
}

/// Lo que hacen los pasos lentos, programable por prueba.
#[derive(Default)]
pub struct Guion {
    /// Respuestas del planificador en orden; la última se repite.
    pub planes: Vec<Result<Vec<Corte>, ErrorPaso>>,
    /// Problemas del control de calidad por llamada; vacío = pasa.
    pub controles: Vec<Vec<String>>,
    pub montar: Option<ErrorPaso>,
    pub llamadas_planear: u32,
    pub llamadas_montar: u32,
    pub llamadas_controlar: u32,
    pub llamadas_transcribir: u32,
    /// Algo que ocurre mientras Whisper transcribe un material (por ejemplo, que pase el tiempo).
    pub al_transcribir: Option<Box<dyn Fn() + Send>>,
    /// Lo que recibió el planificador la última vez.
    pub ultimo_encargo: Option<Encargo>,
    /// Algo que ocurre mientras el agente piensa (por ejemplo, que venza un permiso o pase el tiempo).
    pub al_planear: Option<Box<dyn Fn() + Send>>,
}

/// Los tres pasos lentos con su guion compartido.
#[derive(Clone, Default)]
pub struct Pasos(pub Arc<Mutex<Guion>>);

impl Transcriptor for Pasos {
    async fn transcribir(&self, _: &Path) -> Result<Vec<Palabra>, ErrorPaso> {
        let mut g = self.0.lock().unwrap();
        g.llamadas_transcribir += 1;
        if let Some(f) = &g.al_transcribir {
            f();
        }
        Ok(vec![Palabra {
            texto: "hola".into(),
            inicio_ms: 0,
            fin_ms: 500,
        }])
    }
}

impl Planificador for Pasos {
    async fn planear(&self, e: &Encargo) -> Result<PropuestaPlan, ErrorPaso> {
        let mut g = self.0.lock().unwrap();
        g.llamadas_planear += 1;
        g.ultimo_encargo = Some(e.clone());
        if let Some(f) = &g.al_planear {
            f();
        }
        let i = (g.llamadas_planear as usize - 1).min(g.planes.len() - 1);
        let cortes = g.planes[i].clone()?;
        Ok(PropuestaPlan {
            titulo: "Plan".into(),
            cortes,
            con_subtitulos: true,
            skill: SkillUsada {
                clave: "reels".into(),
                version: "1".into(),
            },
            tokens: 100,
        })
    }
}

impl Montador for Pasos {
    async fn medir(&self, _: &Path) -> Result<(String, u32), ErrorPaso> {
        Ok(("b".repeat(64), 30_000))
    }

    async fn montar(
        &self,
        _: &PlanEdicion,
        _: Formato,
        _: &[MaterialParaMontar],
        destino: &Path,
    ) -> Result<VideoMontado, ErrorPaso> {
        let mut g = self.0.lock().unwrap();
        g.llamadas_montar += 1;
        match g.montar.clone() {
            Some(e) => Err(e),
            None => Ok(VideoMontado {
                ruta: destino.to_path_buf(),
            }),
        }
    }

    async fn controlar(
        &self,
        v: &VideoMontado,
        plan: &PlanEdicion,
        _: Formato,
    ) -> Result<ControlCalidad, ErrorPaso> {
        let mut g = self.0.lock().unwrap();
        g.llamadas_controlar += 1;
        let i = (g.llamadas_controlar as usize - 1).min(g.controles.len().saturating_sub(1));
        let problemas = g.controles.get(i).cloned().unwrap_or_default();
        let _ = v;
        Ok(ControlCalidad {
            duracion_ms: plan.duracion_ms() as u32,
            ancho: 1080,
            alto: 1920,
            problemas,
        })
    }
}

/// Un corte válido de `duracion_ms` sobre el material de pruebas (el gancho si es el primero).
pub fn corte(inicio_ms: u32, fin_ms: u32, gancho: bool) -> Corte {
    Corte {
        material: MATERIAL,
        inicio_ms,
        fin_ms,
        es_gancho: gancho,
    }
}

/// Un plan válido de 30 segundos.
pub fn plan_bueno() -> Vec<Corte> {
    vec![corte(0, 15_000, true), corte(20_000, 35_000, false)]
}

/// Un plan que no cumple (dura 3 s y se pidieron 30).
pub fn plan_corto() -> Vec<Corte> {
    vec![corte(0, 3_000, true)]
}
