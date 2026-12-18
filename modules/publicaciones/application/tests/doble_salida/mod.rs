//! Dobles en memoria de los puertos de aprobar y publicar (spec 023): el almacén de salida, la empresa, los canales, las marcas
//! visibles, el reloj, la cola del trabajador y la red. Cumplen el mismo contrato que los adaptadores de PostgreSQL y el simulador
//! (LSP): una decisión solo se toma si la pieza seguía por aprobar, y un registro solo si el destino seguía en su estado.
#![allow(clippy::unwrap_used, dead_code)]

use kernel::{
    Actor, CanalId, EmpresaId, ErrorAlmacen, EventoAuditoria, MarcaId, MarcasVisibles, Membresia, Permiso,
    UsuarioId,
};
use publicaciones_application::ports::outbound::*;
use publicaciones_domain::{
    Estado, EstadoDestino, Formato, Plataforma, ReglaRed, ReglasAprobacion, Ubicacion,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

pub const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
pub const OTRA: EmpresaId = EmpresaId::desde(Uuid::from_u128(2));
pub const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(10));
pub const PUB: PublicacionId = PublicacionId::desde(Uuid::from_u128(20));
pub const CANAL_IG: CanalId = CanalId::desde(Uuid::from_u128(30));
pub const CANAL_TT: CanalId = CanalId::desde(Uuid::from_u128(31));
pub const PERSONA: Uuid = Uuid::from_u128(40);

/// 2026-12-17 15:00 UTC.
pub fn ahora() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_797_519_600).unwrap()
}

/// Un actor con un rol activo en [`EMPRESA`] y esos permisos.
pub fn actor(permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(PERSONA)),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: EMPRESA,
            rol: "Coordinación de marketing".into(),
            permisos: permisos.to_vec(),
            activa: true,
        }],
    }
}

/// Coordinación: ver, aprobar, programar y reglas.
pub fn coordinacion() -> Actor {
    actor(&[
        Permiso::PublicacionesVer,
        Permiso::PublicacionesAprobar,
        Permiso::PublicacionesProgramar,
        Permiso::PublicacionesReglas,
    ])
}

/// Marketing: ver y programar, sin aprobar.
pub fn marketing() -> Actor {
    actor(&[Permiso::PublicacionesVer, Permiso::PublicacionesProgramar])
}

/// Un destino guardado de [`CANAL_IG`] en el feed.
pub fn destino(n: u128, estado: EstadoDestino) -> DestinoGuardado {
    DestinoGuardado {
        id: DestinoId::desde(Uuid::from_u128(100 + n)),
        canal: CANAL_IG,
        ubicacion: Ubicacion::Feed,
        estado,
        programada_para: Some(ahora() + time::Duration::hours(2)),
    }
}

/// Un carrusel por aprobar de tres láminas con imagen y un destino programado.
pub fn pieza(formato: &str) -> PiezaParaDecidir {
    PiezaParaDecidir {
        estado: Estado::PorAprobar,
        marca: MARCA,
        formato: formato.into(),
        titulo: "Cómo fijar tu precio".into(),
        texto: "Tu precio dice quién eres. #EscuelaRenaser".into(),
        hashtags: 1,
        laminas_con_imagen: vec![true, true, true],
        enviada_a_aprobar_en: Some(ahora() - time::Duration::hours(1)),
        destinos: vec![destino(1, EstadoDestino::Programada)],
    }
}

/// Lo que guarda el almacén falso.
#[derive(Default)]
pub struct Guardado {
    pub piezas: HashMap<PublicacionId, PiezaParaDecidir>,
    pub revisar_todo: Option<bool>,
    pub formatos: Vec<(String, bool)>,
    pub auditoria: Vec<EventoAuditoria>,
    pub revisiones: Vec<RevisionNueva>,
    pub notas: Vec<String>,
    /// (acción, entidad) ya hechas en el «pedido en curso».
    pub hechos: Vec<(&'static str, Uuid)>,
    pub decisiones: u32,
    /// Si es verdadero, la próxima decisión pierde la carrera.
    pub otra_gana: bool,
}

/// El almacén de salida en memoria.
#[derive(Clone, Default)]
pub struct AlmacenFalso(pub Arc<Mutex<Guardado>>);

impl AlmacenFalso {
    pub fn con(pieza: PiezaParaDecidir) -> Self {
        let a = Self::default();
        a.0.lock().unwrap().piezas.insert(PUB, pieza);
        a
    }
    pub fn pieza_(&self) -> PiezaParaDecidir {
        self.0.lock().unwrap().piezas[&PUB].clone()
    }
    pub fn acciones(&self) -> Vec<&'static str> {
        self.0
            .lock()
            .unwrap()
            .auditoria
            .iter()
            .map(EventoAuditoria::accion)
            .collect()
    }
}

impl CargarSalida for AlmacenFalso {
    async fn pieza(
        &self,
        empresa: EmpresaId,
        p: PublicacionId,
    ) -> Result<Option<PiezaParaDecidir>, ErrorAlmacen> {
        Ok((empresa == EMPRESA)
            .then(|| self.0.lock().unwrap().piezas.get(&p).cloned())
            .flatten())
    }
    async fn reglas(&self, _: EmpresaId) -> Result<ReglasAprobacion, ErrorAlmacen> {
        let e = self.0.lock().unwrap();
        Ok(
            ReglasAprobacion::desde_guardado(
                e.revisar_todo,
                e.formatos.iter().map(|(f, r)| (f.as_str(), *r)),
            )
            .unwrap(),
        )
    }
}

impl DecidirPublicacion for AlmacenFalso {
    async fn aprobar(&self, a: Aprobacion) -> Result<Vec<DestinoGuardado>, ErrorDecidir> {
        let mut e = self.0.lock().unwrap();
        e.decisiones += 1;
        if std::mem::take(&mut e.otra_gana) {
            return Err(ErrorDecidir::YaDecidida);
        }
        let mut pieza = e.piezas[&a.publicacion].clone();
        if pieza.estado != Estado::PorAprobar {
            return Err(ErrorDecidir::YaDecidida);
        }
        pieza.estado = Estado::Aprobada;
        for d in &mut pieza.destinos {
            if a.quitar.contains(&d.id) {
                d.estado = EstadoDestino::Cancelada;
            } else if d.estado == EstadoDestino::Programada {
                d.programada_para = Some(a.programada_para);
            }
        }
        if !a.destinos_coinciden(&pieza.destinos) {
            return Err(ErrorDecidir::DestinosCambiados);
        }
        let destinos = pieza.destinos.clone();
        e.piezas.insert(a.publicacion, pieza);
        if let Some(r) = a.revision {
            e.revisiones.push(r);
        }
        e.auditoria.push(a.auditoria);
        Ok(destinos)
    }
    async fn devolver(&self, d: Devolucion) -> Result<Vec<DestinoGuardado>, ErrorDecidir> {
        let mut e = self.0.lock().unwrap();
        e.decisiones += 1;
        let mut pieza = e.piezas[&d.publicacion].clone();
        if pieza.estado != Estado::PorAprobar {
            return Err(ErrorDecidir::YaDecidida);
        }
        pieza.estado = Estado::ConCambios;
        for x in &mut pieza.destinos {
            if let Ok(c) = x.estado.cancelar() {
                x.estado = c;
            }
        }
        let destinos = pieza.destinos.clone();
        e.piezas.insert(d.publicacion, pieza);
        e.revisiones.push(d.revision);
        e.notas.push(d.nota.como_texto().to_owned());
        e.auditoria.push(d.auditoria);
        Ok(destinos)
    }
}

impl GuardarDestinos for AlmacenFalso {
    async fn fijar(&self, f: FijarDestinos) -> Result<Vec<DestinoGuardado>, ErrorDestinos> {
        let mut e = self.0.lock().unwrap();
        let mut pieza = e.piezas[&f.publicacion].clone();
        pieza.destinos = f
            .destinos
            .iter()
            .zip(1u128..)
            .map(|(p, n)| DestinoGuardado {
                id: DestinoId::desde(Uuid::from_u128(500 + n)),
                canal: p.canal,
                ubicacion: p.ubicacion,
                estado: EstadoDestino::Programada,
                programada_para: Some(f.programada_para),
            })
            .collect();
        let destinos = pieza.destinos.clone();
        e.piezas.insert(f.publicacion, pieza);
        e.auditoria.push(f.auditoria);
        Ok(destinos)
    }
    async fn mover(&self, m: Movimiento) -> Result<DestinoGuardado, ErrorDestinos> {
        let mut e = self.0.lock().unwrap();
        let mut pieza = e.piezas[&m.publicacion].clone();
        let d = pieza.destinos.iter_mut().find(|d| d.id == m.destino).unwrap();
        if d.estado != m.desde {
            return Err(ErrorDestinos::Cambiado);
        }
        d.estado = m.hacia;
        if m.programada_para.is_some() {
            d.programada_para = m.programada_para;
        }
        let movido = d.clone();
        e.piezas.insert(m.publicacion, pieza);
        e.auditoria.push(m.auditoria);
        Ok(movido)
    }
}

impl GuardarReglasAprobacion for AlmacenFalso {
    async fn fijar_formato(
        &self,
        _: EmpresaId,
        f: &'static str,
        r: bool,
        a: EventoAuditoria,
    ) -> Result<(), ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        e.formatos.retain(|(x, _)| x != f);
        e.formatos.push((f.into(), r));
        e.auditoria.push(a);
        Ok(())
    }
    async fn fijar_revisar_todo(
        &self,
        _: EmpresaId,
        activo: bool,
        a: EventoAuditoria,
    ) -> Result<(), ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        e.revisar_todo = Some(activo);
        e.auditoria.push(a);
        Ok(())
    }
}

impl ComandoRepetido for AlmacenFalso {
    async fn ya_hecho(
        &self,
        _: EmpresaId,
        accion: &'static str,
        entidad: Uuid,
    ) -> Result<bool, ErrorAlmacen> {
        Ok(self.0.lock().unwrap().hechos.contains(&(accion, entidad)))
    }
}

impl CargarReglaRed for AlmacenFalso {
    async fn regla(
        &self,
        _: EmpresaId,
        _: MarcaId,
        p: Plataforma,
        _: Formato,
    ) -> Result<Option<ReglaRed>, ErrorAlmacen> {
        Ok(Some(ReglaRed::nueva(p, 5, 2200).unwrap()))
    }
}

/// La empresa: activa, suspendida o inexistente, con su zona.
#[derive(Clone, Copy)]
pub struct EmpresaFalsa(pub Option<bool>);

impl EstadoDeEmpresa for EmpresaFalsa {
    async fn esta_activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(if empresa == EMPRESA { self.0 } else { Some(true) })
    }
}

impl ZonaDeEmpresa for EmpresaFalsa {
    async fn zona_horaria(&self, _: EmpresaId) -> Result<String, ErrorAlmacen> {
        Ok("America/Lima".into())
    }
}

/// Un canal de Instagram o TikTok de [`MARCA`], conectado.
pub fn canal(id: CanalId, red: Plataforma) -> CanalDeSalida {
    CanalDeSalida {
        id,
        marca: Some(MARCA),
        red: Some(red),
        nombre: format!("@{}", red.como_texto()),
        cuenta_externa: format!("cuenta-{}", red.como_texto()),
        conectado: true,
        requiere_autorizacion: false,
    }
}

/// Los canales de la empresa.
#[derive(Clone)]
pub struct CanalesFalsos(pub Arc<Mutex<HashMap<CanalId, CanalDeSalida>>>);

impl Default for CanalesFalsos {
    fn default() -> Self {
        let mut m = HashMap::new();
        m.insert(CANAL_IG, canal(CANAL_IG, Plataforma::Instagram));
        m.insert(CANAL_TT, canal(CANAL_TT, Plataforma::Tiktok));
        Self(Arc::new(Mutex::new(m)))
    }
}

impl CanalesFalsos {
    pub fn cambiar(&self, id: CanalId, f: impl FnOnce(&mut CanalDeSalida)) {
        f(self.0.lock().unwrap().get_mut(&id).unwrap());
    }
}

impl LeerCanales for CanalesFalsos {
    async fn canal(&self, empresa: EmpresaId, id: CanalId) -> Result<Option<CanalDeSalida>, ErrorAlmacen> {
        Ok((empresa == EMPRESA)
            .then(|| self.0.lock().unwrap().get(&id).cloned())
            .flatten())
    }
}

/// Qué marcas ve cada persona.
#[derive(Clone)]
pub struct VisiblesFalsas(pub MarcasVisibles);

impl LeerMarcasVisibles for VisiblesFalsas {
    async fn marcas_visibles(&self, _: EmpresaId, _: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
        Ok(self.0.clone())
    }
}

/// Un reloj que siempre da [`ahora`] más lo que se le sume.
#[derive(Clone, Default)]
pub struct RelojFijo(pub Arc<Mutex<time::Duration>>);

impl RelojFijo {
    pub fn avanzar(&self, d: time::Duration) {
        *self.0.lock().unwrap() += d;
    }
}

impl Reloj for RelojFijo {
    fn ahora(&self) -> OffsetDateTime {
        ahora() + *self.0.lock().unwrap()
    }
}

/// Un destino en la cola del trabajador.
#[derive(Clone, Debug)]
pub struct EnCola {
    pub reclamado: DestinoReclamado,
    pub estado: EstadoDestino,
    pub id_externo: Option<String>,
    pub error: Option<String>,
    pub detalle: Option<String>,
    pub intentos_registrados: u32,
}

/// La cola en memoria: un solo destino, la pieza que sale y lo registrado.
#[derive(Clone)]
pub struct ColaFalsa(pub Arc<Mutex<(EnCola, PiezaParaPublicar, Vec<Registro>, Vec<Metricas>)>>);

impl ColaFalsa {
    pub fn nueva(red: Plataforma, estado: Estado, texto: &str) -> Self {
        let reclamado = DestinoReclamado {
            empresa: EMPRESA,
            destino: DestinoId::desde(Uuid::from_u128(900)),
            publicacion: PUB,
            canal: if red == Plataforma::Tiktok {
                CANAL_TT
            } else {
                CANAL_IG
            },
            ubicacion: Ubicacion::Feed,
            intentos: 0,
        };
        let pieza = PiezaParaPublicar {
            estado,
            titulo: "Cómo fijar tu precio".into(),
            texto: texto.into(),
            laminas: vec![Some(Uuid::from_u128(7))],
        };
        let en_cola = EnCola {
            reclamado,
            estado: EstadoDestino::Programada,
            id_externo: None,
            error: None,
            detalle: None,
            intentos_registrados: 0,
        };
        Self(Arc::new(Mutex::new((en_cola, pieza, Vec::new(), Vec::new()))))
    }
    pub fn destino(&self) -> EnCola {
        self.0.lock().unwrap().0.clone()
    }
    pub fn poner(&self, estado: EstadoDestino, intentos: u16) {
        let mut g = self.0.lock().unwrap();
        g.0.estado = estado;
        g.0.reclamado.intentos = intentos;
    }
    pub fn registros(&self) -> Vec<Registro> {
        self.0.lock().unwrap().2.clone()
    }
    pub fn metricas(&self) -> Vec<Metricas> {
        self.0.lock().unwrap().3.clone()
    }
}

impl ColaSalidas for ColaFalsa {
    async fn arriendos_vencidos(
        &self,
        _: OffsetDateTime,
        _: u16,
    ) -> Result<Vec<DestinoReclamado>, ErrorAlmacen> {
        let g = self.0.lock().unwrap();
        Ok((g.0.estado == EstadoDestino::Publicando)
            .then(|| g.0.reclamado.clone())
            .into_iter()
            .collect())
    }
    async fn reclamar(
        &self,
        _: OffsetDateTime,
        _: std::time::Duration,
    ) -> Result<Option<DestinoReclamado>, ErrorAlmacen> {
        let mut g = self.0.lock().unwrap();
        match g.0.estado.reclamar() {
            Ok(e) => {
                g.0.estado = e;
                g.0.reclamado.intentos += 1;
                Ok(Some(g.0.reclamado.clone()))
            }
            Err(_) => Ok(None),
        }
    }
    async fn pieza(&self, _: EmpresaId, _: PublicacionId) -> Result<Option<PiezaParaPublicar>, ErrorAlmacen> {
        Ok(Some(self.0.lock().unwrap().1.clone()))
    }
    async fn registrar(&self, r: Registro) -> Result<bool, ErrorAlmacen> {
        let mut g = self.0.lock().unwrap();
        if g.0.estado != r.desde {
            return Ok(false);
        }
        g.0.estado = r.hacia;
        g.0.id_externo = r.id_externo.clone().or(g.0.id_externo.take());
        g.0.error = r.error.clone();
        g.0.detalle = r.detalle.clone();
        if r.descontar_intento {
            g.0.reclamado.intentos -= 1;
        }
        if r.intento.is_some() {
            g.0.intentos_registrados += 1;
        }
        g.2.push(r);
        Ok(true)
    }
    async fn por_verificar(&self, _: OffsetDateTime, _: u16) -> Result<Vec<DestinoReclamado>, ErrorAlmacen> {
        let g = self.0.lock().unwrap();
        Ok((g.0.estado == EstadoDestino::SinConfirmar)
            .then(|| g.0.reclamado.clone())
            .into_iter()
            .collect())
    }
    async fn por_medir(
        &self,
        _: Date,
        _: OffsetDateTime,
        _: u16,
    ) -> Result<Vec<DestinoPorMedir>, ErrorAlmacen> {
        let g = self.0.lock().unwrap();
        Ok(match (&g.0.estado, &g.0.id_externo, g.3.is_empty()) {
            (EstadoDestino::Publicada, Some(id), true) => vec![DestinoPorMedir {
                empresa: EMPRESA,
                destino: g.0.reclamado.destino,
                canal: g.0.reclamado.canal,
                id_externo: id.clone(),
            }],
            _ => vec![],
        })
    }
    async fn guardar_metricas(&self, _: &DestinoPorMedir, _: Date, m: Metricas) -> Result<(), ErrorAlmacen> {
        self.0.lock().unwrap().3.push(m);
        Ok(())
    }
}

/// La red falsa: responde lo que diga su guion (el último se repite), cuenta las entregas y dice si encuentra lo incierto.
#[derive(Clone)]
pub struct RedFalsa(pub Arc<Mutex<(Vec<ResultadoPublicacion>, u32, bool)>>);

impl RedFalsa {
    pub fn con(guion: Vec<ResultadoPublicacion>, encuentra: bool) -> Self {
        Self(Arc::new(Mutex::new((guion, 0, encuentra))))
    }
    pub fn entregas(&self) -> u32 {
        self.0.lock().unwrap().1
    }
}

impl PublicarEnRed for RedFalsa {
    async fn publicar(&self, _: &SolicitudPublicacion) -> ResultadoPublicacion {
        let mut g = self.0.lock().unwrap();
        let i = (g.1 as usize).min(g.0.len() - 1);
        g.1 += 1;
        g.0[i].clone()
    }
}

impl VerificarEnRed for RedFalsa {
    async fn buscar_reciente(&self, _: Plataforma, _: &str, _: &str) -> Option<Hallazgo> {
        self.0.lock().unwrap().2.then(|| Hallazgo {
            id_externo: "sim-encontrada".into(),
            enlace: "https://simulado.local/x".into(),
        })
    }
}

impl MedirEnRed for RedFalsa {
    async fn medir(&self, _: Plataforma, _: &str, _: &str, _: Date) -> Option<Metricas> {
        Some(Metricas {
            alcance: 10,
            visualizaciones: 20,
            interacciones: 3,
            clics: 1,
        })
    }
}

/// Publicada en la red falsa.
pub fn publicada() -> ResultadoPublicacion {
    ResultadoPublicacion::Publicada {
        id_externo: "sim-1".into(),
        enlace: "https://simulado.local/sim-1".into(),
        detalle: None,
    }
}
