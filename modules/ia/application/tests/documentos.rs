//! Los casos de uso de documentos (spec 025) con dobles de sus puertos: permisos, idempotencia por `origen`, roles y marca
//! de la empresa, cambios de estado, el trabajador de vectores con sus reintentos y la búsqueda por similitud que no llama a
//! ningún modelo sin rol. Los vectores falsos son deterministas y del ancho real de la columna.
#![allow(clippy::unwrap_used)]

#[path = "../../tests/apoyo/vectores.rs"]
mod vectores;
use vectores::vector_de;

use ia_api::{ErrorIa, FragmentoSimilar, RecuperacionIa};
use ia_application::{
    ArriendoVectores, BuscarSimilares, ColaDeEmbeddings, ComandosDocumentos, ConfigEmbeddings,
    ConsultasDocumentos, DocumentoVista, EmpresasDeDocumentos, ErrorDocumentos, EstadoActual,
    FiltroSimilitud, GuardarDocumento, GuardarRolesDocumento, LeerDocumentos, LotePendiente, PasoEmbeddings,
    Reloj, ResultadoSubida, RolesDeDocumentos, ServicioComandosDocumentos, ServicioConsultasDocumentos,
    ServicioEmbeddings, ServicioRecuperacion, SubirDocumento, VolverVectores,
};
use ia_domain::{
    DocumentoId, Embedding, EstadoDocumento, MAX_DOCUMENTOS_EMPRESA, MotivoFalloDocumento, NuevoDocumento,
    RolesDocumento,
};
use kernel::{Actor, Autor, EmpresaId, ErrorAlmacen, Limite, MarcaId, Membresia, Permiso, RolId, UsuarioId};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

const A: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const B: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xb));
const SUSPENDIDA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xc));
const MARCA_A: MarcaId = MarcaId::desde(Uuid::from_u128(0x3a));
const MARCA_B: MarcaId = MarcaId::desde(Uuid::from_u128(0x3b));
const ROL_COORDINACION: RolId = RolId::desde(Uuid::from_u128(0x21));
const ROL_MARKETING: RolId = RolId::desde(Uuid::from_u128(0x22));
const ROL_DE_B: RolId = RolId::desde(Uuid::from_u128(0x2b));
const ROSA: UsuarioId = UsuarioId::desde(Uuid::from_u128(0x501));
const JUAN: UsuarioId = UsuarioId::desde(Uuid::from_u128(0x502));
const SUSPENDIDO: UsuarioId = UsuarioId::desde(Uuid::from_u128(0x503));

/// Un documento guardado en memoria, con sus fragmentos `(texto, modelo, vector)` y sus roles.
#[derive(Clone)]
struct Guardado {
    version: i64,
    empresa: EmpresaId,
    titulo: String,
    origen: String,
    marca: Option<MarcaId>,
    estado: EstadoDocumento,
    intentos: i16,
    motivo: Option<MotivoFalloDocumento>,
    siguiente: Option<OffsetDateTime>,
    fragmentos: Vec<(String, Option<(String, Embedding)>)>,
    roles: Vec<RolId>,
}

/// El almacén de documentos en memoria: implementa los puertos de escritura, de lectura, de la cola y de similitud con el
/// mismo contrato que el adaptador de PostgreSQL (LSP). Anota cada acción auditada.
#[derive(Clone, Default)]
struct Almacen {
    docs: Arc<Mutex<Vec<(DocumentoId, Guardado)>>>,
    auditoria: Arc<Mutex<Vec<&'static str>>>,
}

impl Almacen {
    /// Copia el registro para inspeccionarlo sin retener el candado en las aserciones.
    fn doc(&self, id: DocumentoId) -> Guardado {
        self.docs
            .lock()
            .unwrap()
            .iter()
            .find(|(i, _)| *i == id)
            .unwrap()
            .1
            .clone()
    }

    /// Aplica la actualización de la cola al registro bajo un único candado.
    fn cambiar(&self, id: DocumentoId, f: impl FnOnce(&mut Guardado)) {
        let mut docs = self.docs.lock().unwrap();
        f(&mut docs.iter_mut().find(|(i, _)| *i == id).unwrap().1);
    }
}

/// Cuenta los fragmentos y sus vectores para las respuestas de listar y ver.
fn vista(id: DocumentoId, g: &Guardado) -> DocumentoVista {
    DocumentoVista {
        id,
        titulo: g.titulo.clone(),
        origen: g.origen.clone(),
        tema: None,
        marca: g.marca,
        estado: g.estado,
        motivo_fallo: g.motivo,
        intentos: g.intentos,
        fragmentos: i64::try_from(g.fragmentos.len()).unwrap(),
        con_vector: i64::try_from(g.fragmentos.iter().filter(|f| f.1.is_some()).count()).unwrap(),
        roles: g.roles.clone(),
        creado_en: OffsetDateTime::UNIX_EPOCH,
    }
}

impl GuardarDocumento for Almacen {
    /// Respeta el origen y el tope por empresa antes de registrar la subida en memoria.
    async fn subir(
        &self,
        empresa: EmpresaId,
        d: &NuevoDocumento,
        roles: &RolesDocumento,
        _autor: &Autor,
    ) -> Result<ResultadoSubida, ErrorAlmacen> {
        let mut docs = self.docs.lock().unwrap();
        if let Some((id, _)) = docs
            .iter()
            .find(|(_, g)| g.empresa == empresa && g.origen == d.origen())
        {
            return Ok(ResultadoSubida::YaExistia(*id));
        }
        let de_la_empresa = docs.iter().filter(|(_, g)| g.empresa == empresa).count();
        if i64::try_from(de_la_empresa).unwrap() >= MAX_DOCUMENTOS_EMPRESA {
            return Ok(ResultadoSubida::TopeAlcanzado);
        }
        let id = DocumentoId::desde(Uuid::from_u128(1000 + u128::try_from(docs.len()).unwrap()));
        docs.push((
            id,
            Guardado {
                version: 0,
                empresa,
                titulo: d.titulo().into(),
                origen: d.origen().into(),
                marca: d.marca(),
                estado: EstadoDocumento::Procesando,
                intentos: 0,
                motivo: None,
                siguiente: None,
                fragmentos: d.fragmentos().iter().map(|t| (t.clone(), None)).collect(),
                roles: roles.como_lista().to_vec(),
            },
        ));
        self.auditoria.lock().unwrap().push("subir");
        Ok(ResultadoSubida::Creado(id))
    }

    /// Cuenta los vectores pendientes para que el comando decida si reactivar como listo.
    async fn estado_actual(
        &self,
        empresa: EmpresaId,
        id: DocumentoId,
    ) -> Result<Option<EstadoActual>, ErrorAlmacen> {
        Ok(self
            .docs
            .lock()
            .unwrap()
            .iter()
            .find(|(i, g)| *i == id && g.empresa == empresa)
            .map(|(_, g)| EstadoActual {
                estado: g.estado,
                quedan_pendientes: g.fragmentos.iter().any(|f| f.1.is_none()),
            }))
    }

    /// Compara el estado que leyó el comando antes de guardar y auditar el nuevo.
    async fn cambiar_estado(
        &self,
        empresa: EmpresaId,
        id: DocumentoId,
        antes: EstadoDocumento,
        despues: EstadoDocumento,
        accion: &'static str,
        _autor: &Autor,
    ) -> Result<bool, ErrorAlmacen> {
        let mut docs = self.docs.lock().unwrap();
        let Some((_, g)) = docs
            .iter_mut()
            .find(|(i, g)| *i == id && g.empresa == empresa && g.estado == antes)
        else {
            return Ok(false);
        };
        g.estado = despues;
        g.version += 1;
        if despues == EstadoDocumento::Procesando {
            g.siguiente = None;
            g.intentos = 0;
            g.motivo = None;
        }
        self.auditoria.lock().unwrap().push(accion);
        Ok(true)
    }
}

impl GuardarRolesDocumento for Almacen {
    /// Sustituye los destinatarios del documento de la empresa y anota la acción.
    async fn reemplazar_roles(
        &self,
        empresa: EmpresaId,
        id: DocumentoId,
        roles: &RolesDocumento,
        _autor: &Autor,
    ) -> Result<bool, ErrorAlmacen> {
        let mut docs = self.docs.lock().unwrap();
        let Some((_, g)) = docs.iter_mut().find(|(i, g)| *i == id && g.empresa == empresa) else {
            return Ok(false);
        };
        g.roles = roles.como_lista().to_vec();
        self.auditoria.lock().unwrap().push("roles");
        Ok(true)
    }
}

impl LeerDocumentos for Almacen {
    /// Filtra por empresa y cursor y arma cada vista de la página con el mismo criterio que ver.
    async fn listar(
        &self,
        empresa: EmpresaId,
        despues: Option<DocumentoId>,
        limite: Limite,
    ) -> Result<Vec<DocumentoVista>, ErrorAlmacen> {
        Ok(self
            .docs
            .lock()
            .unwrap()
            .iter()
            .filter(|(i, g)| g.empresa == empresa && despues.is_none_or(|d| *i > d))
            .take(usize::from(limite.valor()) + 1)
            .map(|(i, g)| vista(*i, g))
            .collect())
    }

    /// Proyecta el registro como vista solo cuando pertenece a la empresa solicitada.
    async fn ver(&self, empresa: EmpresaId, id: DocumentoId) -> Result<Option<DocumentoVista>, ErrorAlmacen> {
        Ok(self
            .docs
            .lock()
            .unwrap()
            .iter()
            .find(|(i, g)| *i == id && g.empresa == empresa)
            .map(|(i, g)| vista(*i, g)))
    }
}

impl ColaDeEmbeddings for Almacen {
    /// Reserva el primer documento disponible y devuelve al trabajador sus fragmentos pendientes.
    async fn tomar(
        &self,
        ahora: OffsetDateTime,
        arrendar_hasta: OffsetDateTime,
        max: u16,
    ) -> Result<Option<LotePendiente>, ErrorAlmacen> {
        let mut docs = self.docs.lock().unwrap();
        let Some((id, g)) = docs
            .iter_mut()
            .find(|(_, g)| g.estado == EstadoDocumento::Procesando && g.siguiente.is_none_or(|s| s <= ahora))
        else {
            return Ok(None);
        };
        g.siguiente = Some(arrendar_hasta);
        g.version += 1;
        let fragmentos = g
            .fragmentos
            .iter()
            .enumerate()
            .filter(|(_, f)| f.1.is_none())
            .take(usize::from(max))
            .map(|(i, f)| (i32::try_from(i).unwrap(), f.0.clone()))
            .collect();
        Ok(Some(LotePendiente {
            arriendo: ArriendoVectores {
                version: g.version,
                vence: arrendar_hasta,
            },
            empresa: g.empresa,
            documento: *id,
            marca: g.marca,
            intentos: g.intentos,
            fragmentos,
        }))
    }

    /// Completa el lote sin sobrescribir vectores y marca el documento listo al terminar.
    async fn guardar_vectores(
        &self,
        empresa: EmpresaId,
        id: DocumentoId,
        arriendo: ArriendoVectores,
        modelo: &str,
        vectores: &[(i32, Embedding)],
    ) -> Result<Option<bool>, ErrorAlmacen> {
        let mut listo = None;
        self.cambiar(id, |g| {
            if !g.tiene_arriendo(empresa, arriendo) {
                return;
            }
            g.version += 1;
            g.siguiente = None;
            for (orden, v) in vectores {
                let f = &mut g.fragmentos[usize::try_from(*orden).unwrap()];
                if f.1.is_none() {
                    f.1 = Some((modelo.to_owned(), v.clone()));
                }
            }
            let completo = g.fragmentos.iter().all(|f| f.1.is_some());
            if completo {
                g.estado = EstadoDocumento::Listo;
                g.intentos = 0;
                g.motivo = None;
            }
            listo = Some(completo);
        });
        Ok(listo)
    }

    /// Anota la espera del trabajador y marca el documento fallido al agotar sus intentos.
    async fn registrar_fallo(
        &self,
        empresa: EmpresaId,
        id: DocumentoId,
        arriendo: ArriendoVectores,
        motivo: MotivoFalloDocumento,
        siguiente: OffsetDateTime,
        max_intentos: i16,
    ) -> Result<bool, ErrorAlmacen> {
        let mut anotado = false;
        self.cambiar(id, |g| {
            if !g.tiene_arriendo(empresa, arriendo) {
                return;
            }
            anotado = true;
            g.version += 1;
            g.intentos += 1;
            g.motivo = Some(motivo);
            g.siguiente = Some(siguiente);
            if g.intentos >= max_intentos {
                g.estado = EstadoDocumento::Fallido;
            }
        });
        Ok(anotado)
    }
}

impl Guardado {
    /// La cola en memoria comprueba la versión y el vencimiento antes de cambiar los vectores o los intentos.
    fn tiene_arriendo(&self, empresa: EmpresaId, arriendo: ArriendoVectores) -> bool {
        self.empresa == empresa
            && self.estado == EstadoDocumento::Procesando
            && self.version == arriendo.version
            && self.siguiente == Some(arriendo.vence)
    }
}

/// La similitud en memoria con el mismo filtro que la consulta de la base: empresa, `listo`, modelo, marca y rol.
impl BuscarSimilares for Almacen {
    async fn buscar(
        &self,
        empresa: EmpresaId,
        filtro: &FiltroSimilitud,
        pregunta: &Embedding,
    ) -> Result<Vec<FragmentoSimilar>, ErrorAlmacen> {
        let mut r: Vec<FragmentoSimilar> = Vec::new();
        for (id, g) in self.docs.lock().unwrap().iter() {
            let pasa = g.empresa == empresa
                && g.estado == EstadoDocumento::Listo
                && g.marca.is_none_or(|m| Some(m) == filtro.marca)
                && g.roles.contains(&filtro.rol);
            if !pasa {
                continue;
            }
            for (orden, (texto, v)) in g.fragmentos.iter().enumerate() {
                if let Some((modelo, v)) = v
                    && *modelo == filtro.modelo
                {
                    r.push(FragmentoSimilar {
                        documento: id.valor(),
                        orden: i32::try_from(orden).unwrap(),
                        titulo: g.titulo.clone(),
                        texto: texto.clone(),
                        distancia: distancia(v, pregunta),
                    });
                }
            }
        }
        r.sort_by(|a, b| a.distancia.total_cmp(&b.distancia));
        r.truncate(usize::from(filtro.k));
        Ok(r)
    }
}

/// Distancia coseno, como `<=>` de pgvector.
fn distancia(a: &Embedding, b: &Embedding) -> f64 {
    let (mut ab, mut aa, mut bb) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (x, y) in a.valores().iter().zip(b.valores()) {
        let (x, y) = (f64::from(*x), f64::from(*y));
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    1.0 - ab / (aa.sqrt() * bb.sqrt()).max(f64::MIN_POSITIVE)
}

/// Empresas A y B activas, la suspendida, y la marca de cada una.
#[derive(Clone, Default)]
struct Empresas;

impl EmpresasDeDocumentos for Empresas {
    /// Distingue empresa activa, suspendida y desconocida para las pruebas de acceso.
    async fn activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(match empresa {
            e if e == A || e == B => Some(true),
            e if e == SUSPENDIDA => Some(false),
            _ => None,
        })
    }

    /// Relaciona las marcas de la prueba con su empresa para validar la subida.
    async fn marca_es_de(&self, empresa: EmpresaId, marca: MarcaId) -> Result<bool, ErrorAlmacen> {
        Ok((empresa == A && marca == MARCA_A) || (empresa == B && marca == MARCA_B))
    }
}

/// Los roles: A tiene Coordinación y Marketing; B, uno propio. Rosa es Coordinación en A, Juan es Marketing en A y el
/// suspendido no tiene rol activo.
#[derive(Clone, Default)]
struct Roles;

impl RolesDeDocumentos for Roles {
    /// Devuelve el catálogo de roles que se admite en la subida y en el cambio de roles.
    async fn ids_de_roles(&self, empresa: EmpresaId) -> Result<Vec<RolId>, ErrorAlmacen> {
        Ok(if empresa == A {
            vec![ROL_COORDINACION, ROL_MARKETING]
        } else {
            vec![ROL_DE_B]
        })
    }

    /// Asigna el rol de quien consulta o lo omite si le falta una membresía activa.
    async fn rol_activo(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<RolId>, ErrorAlmacen> {
        Ok(match (empresa == A, usuario) {
            (true, u) if u == ROSA => Some(ROL_COORDINACION),
            (true, u) if u == JUAN => Some(ROL_MARKETING),
            _ => None,
        })
    }
}

/// Vectores falsos y deterministas del ancho real: cada palabra suma 1 en la dimensión de su hash, así dos textos que
/// comparten palabras quedan cerca. Anota cada pedido y puede fallar con un error guionado.
#[derive(Clone, Default)]
struct VectoresFalsos {
    pedidos: Arc<Mutex<Vec<Vec<String>>>>,
    fallas: Arc<Mutex<Vec<ErrorIa>>>,
}

const MODELO: &str = "text-embedding-3-small";

impl VolverVectores for VectoresFalsos {
    /// Registra los textos y devuelve la falla programada o los vectores de prueba.
    async fn vectores(
        &self,
        _empresa: EmpresaId,
        _marca: Option<MarcaId>,
        textos: &[String],
    ) -> Result<(String, Vec<Embedding>), ErrorIa> {
        self.pedidos.lock().unwrap().push(textos.to_vec());
        if let Some(e) = self.fallas.lock().unwrap().pop() {
            return Err(e);
        }
        Ok((MODELO.into(), textos.iter().map(|t| vector_de(t)).collect()))
    }
}

#[derive(Clone)]
struct RelojFijo(Arc<Mutex<OffsetDateTime>>);

impl RelojFijo {
    /// Adelanta el reloj para ensayar los reintentos sin dormir.
    fn avanzar(&self, segundos: i64) {
        *self.0.lock().unwrap() += time::Duration::seconds(segundos);
    }
}

impl Reloj for RelojFijo {
    /// Devuelve la hora fijada por la prueba al trabajador de vectores.
    fn ahora(&self) -> OffsetDateTime {
        *self.0.lock().unwrap()
    }
}

/// Prepara el actor con los permisos que comprobará el caso de uso.
fn actor(empresa: EmpresaId, usuario: UsuarioId, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(usuario),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: "Coordinación de marketing".into(),
            permisos: permisos.to_vec(),
            marcas: None,
            activa: true,
        }],
    }
}

/// Da a Coordinación los permisos de lectura y gestión para las pruebas.
fn coordinacion() -> Actor {
    actor(A, ROSA, &[Permiso::DocumentosVer, Permiso::DocumentosManejar])
}

/// Construye la entrada del comando con el origen, el texto y los destinatarios del escenario.
fn pedido(origen: &str, texto: &str, roles: Vec<RolId>) -> SubirDocumento {
    SubirDocumento {
        titulo: format!("Guía {origen}"),
        origen: origen.into(),
        tema: None,
        marca: None,
        texto: texto.into(),
        roles,
    }
}

struct Mundo {
    almacen: Almacen,
    vectores: VectoresFalsos,
    reloj: RelojFijo,
    comandos: ServicioComandosDocumentos<Almacen, Empresas, Roles>,
    consultas: ServicioConsultasDocumentos<Almacen, Empresas>,
    trabajador: ServicioEmbeddings<Almacen, VectoresFalsos, RelojFijo>,
    busqueda: ServicioRecuperacion<VectoresFalsos, Roles, Almacen>,
}

/// Conecta los comandos, las consultas y el trabajador al mismo almacén en memoria.
fn mundo() -> Mundo {
    let almacen = Almacen::default();
    let vectores = VectoresFalsos::default();
    let reloj = RelojFijo(Arc::new(Mutex::new(OffsetDateTime::UNIX_EPOCH)));
    Mundo {
        comandos: ServicioComandosDocumentos::nuevo(almacen.clone(), Empresas, Roles),
        consultas: ServicioConsultasDocumentos::nuevo(almacen.clone(), Empresas),
        trabajador: ServicioEmbeddings::nuevo(
            almacen.clone(),
            vectores.clone(),
            reloj.clone(),
            ConfigEmbeddings {
                lote: 2,
                ..ConfigEmbeddings::default()
            },
        ),
        busqueda: ServicioRecuperacion::nuevo(vectores.clone(), Roles, almacen.clone()),
        almacen,
        vectores,
        reloj,
    }
}

/// Corre el trabajador hasta que no haya más trabajo (o un tope de vueltas).
async fn vaciar(m: &Mundo) -> Vec<PasoEmbeddings> {
    let mut pasos = Vec::new();
    for _ in 0..50 {
        let p = m.trabajador.paso().await.unwrap();
        if p == PasoEmbeddings::SinTrabajo {
            break;
        }
        pasos.push(p);
    }
    pasos
}

#[tokio::test]
async fn subir_deja_el_documento_procesando_con_sus_fragmentos_y_repetir_el_origen_no_duplica() {
    // Aceptación: 025-R1
    let m = mundo();
    let (d, nuevo) = m
        .comandos
        .subir(
            &coordinacion(),
            A,
            pedido("guia-1", "Delegar es confiar.", vec![ROL_MARKETING]),
        )
        .await
        .unwrap();
    assert!(nuevo);
    assert_eq!(
        (d.estado, d.fragmentos, d.con_vector),
        (EstadoDocumento::Procesando, 1, 0)
    );
    assert_eq!(d.roles, vec![ROL_MARKETING]);
    let (otra, nuevo) = m
        .comandos
        .subir(&coordinacion(), A, pedido("guia-1", "Otro texto.", vec![]))
        .await
        .unwrap();
    assert!(!nuevo);
    assert_eq!(otra.id, d.id, "devuelve el que ya existe");
    assert_eq!(otra.roles, vec![ROL_MARKETING], "y no lo cambia");
    assert_eq!(*m.almacen.auditoria.lock().unwrap(), vec!["subir"]);
}

#[tokio::test]
async fn subir_pide_documentos_manejar_y_la_empresa_activa() {
    // Aceptación: 025-R11
    // Seguridad: sin permiso es 403; una empresa ajena o que no existe, 404; una suspendida no admite cambios.
    let m = mundo();
    let solo_ver = actor(A, ROSA, &[Permiso::DocumentosVer]);
    let p = || pedido("x", "texto", vec![]);
    assert_eq!(
        m.comandos.subir(&solo_ver, A, p()).await,
        Err(ErrorDocumentos::SinPermiso)
    );
    assert_eq!(
        m.comandos.subir(&coordinacion(), B, p()).await,
        Err(ErrorDocumentos::EmpresaNoExiste)
    );
    let de_suspendida = actor(SUSPENDIDA, ROSA, &[Permiso::DocumentosManejar]);
    assert_eq!(
        m.comandos.subir(&de_suspendida, SUSPENDIDA, p()).await,
        Err(ErrorDocumentos::EmpresaNoExiste),
        "un miembro no ve una empresa suspendida"
    );
    let plataforma = Actor {
        usuario: None,
        admin_plataforma: true,
        membresias: vec![],
    };
    assert_eq!(
        m.comandos.subir(&plataforma, SUSPENDIDA, p()).await,
        Err(ErrorDocumentos::EmpresaSuspendida)
    );
    let nadie = EmpresaId::desde(Uuid::from_u128(0xdead));
    assert_eq!(
        m.comandos.subir(&plataforma, nadie, p()).await,
        Err(ErrorDocumentos::EmpresaNoExiste)
    );
    assert!(m.almacen.docs.lock().unwrap().is_empty(), "nada se guardó");
}

#[tokio::test]
async fn un_rol_o_una_marca_de_otra_empresa_no_se_aceptan() {
    // Aceptación: 025-R5
    // Seguridad: no se puede entregar un documento a un rol de otra empresa ni colgarlo de una marca ajena (025-R8).
    let m = mundo();
    let e = m
        .comandos
        .subir(&coordinacion(), A, pedido("x", "texto", vec![ROL_DE_B]))
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorDocumentos::DatoInvalido(ref d) if d.campo == "roles"),
        "{e:?}"
    );
    let mut con_marca = pedido("y", "texto", vec![]);
    con_marca.marca = Some(MARCA_B);
    let e = m.comandos.subir(&coordinacion(), A, con_marca).await.unwrap_err();
    assert!(
        matches!(e, ErrorDocumentos::DatoInvalido(ref d) if d.campo == "marca_id"),
        "{e:?}"
    );
    assert!(m.almacen.docs.lock().unwrap().is_empty());
}

#[tokio::test]
async fn los_datos_invalidos_dicen_su_campo_y_un_texto_enorme_es_demasiado_grande() {
    // Aceptación: 025-R12
    let m = mundo();
    let e = m
        .comandos
        .subir(&coordinacion(), A, pedido("x", "hola\u{0}", vec![]))
        .await
        .unwrap_err();
    assert!(
        matches!(e, ErrorDocumentos::DatoInvalido(ref d) if d.campo == "texto"),
        "{e:?}"
    );
    let grande = "a ".repeat(600 * 1024);
    assert_eq!(
        m.comandos
            .subir(&coordinacion(), A, pedido("x", &grande, vec![]))
            .await,
        Err(ErrorDocumentos::DemasiadoGrande)
    );
}

#[tokio::test]
async fn al_llegar_al_tope_de_documentos_no_se_guarda_otro() {
    // Aceptación: 025-R12
    let m = mundo();
    for i in 0..MAX_DOCUMENTOS_EMPRESA {
        m.comandos
            .subir(&coordinacion(), A, pedido(&format!("o{i}"), "t", vec![]))
            .await
            .unwrap();
    }
    assert_eq!(
        m.comandos
            .subir(&coordinacion(), A, pedido("uno-mas", "t", vec![]))
            .await,
        Err(ErrorDocumentos::TopeDeDocumentos)
    );
}

#[tokio::test]
async fn el_trabajador_calcula_los_vectores_por_lotes_y_deja_el_documento_listo() {
    // Aceptación: 025-R3
    let m = mundo();
    let texto = (0..30)
        .map(|i| format!("Oración número {i} sobre delegar. "))
        .collect::<String>()
        .repeat(6);
    let (d, _) = m
        .comandos
        .subir(&coordinacion(), A, pedido("largo", &texto, vec![ROL_MARKETING]))
        .await
        .unwrap();
    assert!(d.fragmentos > 2);
    let pasos = vaciar(&m).await;
    assert_eq!(pasos.last(), Some(&PasoEmbeddings::Listo));
    assert!(
        m.vectores.pedidos.lock().unwrap().iter().all(|p| p.len() <= 2),
        "lotes de a 2"
    );
    let d = m.consultas.ver(&coordinacion(), A, d.id).await.unwrap();
    assert_eq!((d.estado, d.con_vector), (EstadoDocumento::Listo, d.fragmentos));
}

#[tokio::test]
async fn el_trabajador_descarta_el_resultado_recibido_despues_del_vencimiento() {
    // Aceptación: 025-R3
    struct Lento(RelojFijo);
    impl VolverVectores for Lento {
        /// Simula un proveedor que responde después de los dos minutos de arriendo sin esperar en tiempo real.
        async fn vectores(
            &self,
            _: EmpresaId,
            _: Option<MarcaId>,
            textos: &[String],
        ) -> Result<(String, Vec<Embedding>), ErrorIa> {
            self.0.avanzar(121);
            Ok((MODELO.into(), textos.iter().map(|t| vector_de(t)).collect()))
        }
    }
    let m = mundo();
    let (d, _) = m
        .comandos
        .subir(&coordinacion(), A, pedido("lento", "texto", vec![]))
        .await
        .unwrap();
    let lento = ServicioEmbeddings::nuevo(
        m.almacen.clone(),
        Lento(m.reloj.clone()),
        m.reloj.clone(),
        ConfigEmbeddings::default(),
    );
    assert_eq!(lento.paso().await.unwrap(), PasoEmbeddings::ArriendoPerdido);
    let visto = m.consultas.ver(&coordinacion(), A, d.id).await.unwrap();
    assert_eq!((visto.intentos, visto.con_vector), (0, 0));
    assert_eq!(m.trabajador.paso().await.unwrap(), PasoEmbeddings::Listo);
}

#[tokio::test]
async fn si_el_proveedor_falla_el_documento_espera_y_al_agotar_los_intentos_queda_fallido() {
    // Aceptación: 025-R4
    let m = mundo();
    let (d, _) = m
        .comandos
        .subir(&coordinacion(), A, pedido("g", "texto", vec![]))
        .await
        .unwrap();
    *m.vectores.fallas.lock().unwrap() = vec![ErrorIa::SinRuta; 5];
    assert_eq!(
        m.trabajador.paso().await.unwrap(),
        PasoEmbeddings::Fallo(MotivoFalloDocumento::SinRuta)
    );
    assert_eq!(
        m.trabajador.paso().await.unwrap(),
        PasoEmbeddings::SinTrabajo,
        "espera su hora"
    );
    for _ in 0..4 {
        m.reloj.avanzar(3600);
        assert!(matches!(
            m.trabajador.paso().await.unwrap(),
            PasoEmbeddings::Fallo(_)
        ));
    }
    let g = m.almacen.doc(d.id);
    assert_eq!(
        (g.estado, g.intentos, g.motivo),
        (EstadoDocumento::Fallido, 5, Some(MotivoFalloDocumento::SinRuta))
    );
    m.reloj.avanzar(3600);
    assert_eq!(
        m.trabajador.paso().await.unwrap(),
        PasoEmbeddings::SinTrabajo,
        "un fallido no se retoma solo"
    );

    // Reintentar lo vuelve a procesando con los intentos en cero, y ahora sí queda listo.
    let r = m.comandos.reintentar(&coordinacion(), A, d.id).await.unwrap();
    assert_eq!((r.estado, r.intentos), (EstadoDocumento::Procesando, 0));
    assert_eq!(
        m.almacen.doc(d.id).siguiente,
        None,
        "no conserva la espera anterior"
    );
    assert_eq!(vaciar(&m).await, vec![PasoEmbeddings::Listo]);
}

#[tokio::test]
async fn sin_cupo_el_documento_espera_hasta_que_vuelve_el_cupo() {
    // Aceptación: 025-R4
    let m = mundo();
    let (d, _) = m
        .comandos
        .subir(&coordinacion(), A, pedido("g", "texto", vec![]))
        .await
        .unwrap();
    let vuelve = OffsetDateTime::UNIX_EPOCH + time::Duration::hours(5);
    *m.vectores.fallas.lock().unwrap() = vec![ErrorIa::SinCupo {
        vuelve_en: Some(vuelve),
    }];
    m.trabajador.paso().await.unwrap();
    assert_eq!(m.almacen.doc(d.id).siguiente, Some(vuelve));
}

#[tokio::test]
async fn archivar_reactivar_y_reintentar_solo_desde_donde_tienen_sentido_y_quedan_auditados() {
    // Aceptación: 025-R13
    let m = mundo();
    let (d, _) = m
        .comandos
        .subir(&coordinacion(), A, pedido("g", "texto", vec![]))
        .await
        .unwrap();
    vaciar(&m).await;
    let a = m.comandos.archivar(&coordinacion(), A, d.id).await.unwrap();
    assert_eq!(a.estado, EstadoDocumento::Archivado);
    assert_eq!(
        m.comandos.archivar(&coordinacion(), A, d.id).await,
        Err(ErrorDocumentos::EstadoNoPermite(EstadoDocumento::Archivado))
    );
    assert_eq!(
        m.comandos.reintentar(&coordinacion(), A, d.id).await,
        Err(ErrorDocumentos::EstadoNoPermite(EstadoDocumento::Archivado))
    );
    let r = m.comandos.reactivar(&coordinacion(), A, d.id).await.unwrap();
    assert_eq!(r.estado, EstadoDocumento::Listo, "ya tenía todos sus vectores");
    let otro = DocumentoId::desde(Uuid::from_u128(0xfff));
    assert_eq!(
        m.comandos.archivar(&coordinacion(), A, otro).await,
        Err(ErrorDocumentos::NoExiste)
    );
    assert_eq!(
        *m.almacen.auditoria.lock().unwrap(),
        vec!["subir", "archivar", "reactivar"]
    );
}

#[tokio::test]
async fn cambiar_los_roles_reemplaza_el_conjunto_y_solo_acepta_roles_de_la_empresa() {
    // Aceptación: 025-R5
    let m = mundo();
    let (d, _) = m
        .comandos
        .subir(&coordinacion(), A, pedido("g", "texto", vec![]))
        .await
        .unwrap();
    let r = m
        .comandos
        .cambiar_roles(
            &coordinacion(),
            A,
            d.id,
            vec![ROL_MARKETING, ROL_COORDINACION, ROL_MARKETING],
        )
        .await
        .unwrap();
    assert_eq!(r.roles, vec![ROL_COORDINACION, ROL_MARKETING]);
    let vacio = m
        .comandos
        .cambiar_roles(&coordinacion(), A, d.id, vec![])
        .await
        .unwrap();
    assert!(vacio.roles.is_empty(), "sin filas, nadie");
    assert!(matches!(
        m.comandos
            .cambiar_roles(&coordinacion(), A, d.id, vec![ROL_DE_B])
            .await,
        Err(ErrorDocumentos::DatoInvalido(_))
    ));
}

#[tokio::test]
async fn ver_y_listar_piden_documentos_ver_y_no_muestran_documentos_de_otra_empresa() {
    // Aceptación: 025-R11
    // Seguridad: un documento de otra empresa es 404 aunque se conozca su id (025-R8).
    let m = mundo();
    let (d, _) = m
        .comandos
        .subir(&coordinacion(), A, pedido("g", "texto", vec![]))
        .await
        .unwrap();
    let de_b = actor(B, JUAN, &[Permiso::DocumentosVer]);
    assert_eq!(
        m.consultas.ver(&de_b, B, d.id).await,
        Err(ErrorDocumentos::NoExiste)
    );
    let p = m
        .consultas
        .listar(&de_b, B, None, Limite::desde(None))
        .await
        .unwrap();
    assert!(p.datos.is_empty());
    let sin_permiso = actor(A, JUAN, &[]);
    assert_eq!(
        m.consultas.ver(&sin_permiso, A, d.id).await,
        Err(ErrorDocumentos::SinPermiso)
    );
    let p = m
        .consultas
        .listar(&coordinacion(), A, None, Limite::desde(None))
        .await
        .unwrap();
    assert_eq!(p.datos.len(), 1);
}

/// Sube tres documentos listos: uno para Marketing, uno sin roles y uno para Coordinación, todos sobre delegar.
async fn tres_documentos_listos(m: &Mundo) {
    for (origen, texto, roles) in [
        (
            "para-marketing",
            "Delegar tareas en marketing",
            vec![ROL_MARKETING],
        ),
        ("sin-roles", "Delegar tareas sin roles secreto", vec![]),
        (
            "para-coordinacion",
            "Delegar tareas en coordinación",
            vec![ROL_COORDINACION],
        ),
    ] {
        m.comandos
            .subir(&coordinacion(), A, pedido(origen, texto, roles))
            .await
            .unwrap();
    }
    vaciar(m).await;
}

#[tokio::test]
async fn la_busqueda_por_similitud_solo_entrega_lo_del_rol_de_quien_recibe() {
    // Aceptación: 025-R6
    let m = mundo();
    tres_documentos_listos(&m).await;
    let de_juan = m
        .busqueda
        .buscar_similares(A, JUAN, None, "delegar tareas", 5)
        .await
        .unwrap();
    assert_eq!(de_juan.len(), 1);
    assert_eq!(de_juan[0].texto, "Delegar tareas en marketing");
    let de_rosa = m
        .busqueda
        .buscar_similares(A, ROSA, None, "delegar tareas", 5)
        .await
        .unwrap();
    assert_eq!(de_rosa[0].texto, "Delegar tareas en coordinación");
    assert!(
        de_juan
            .iter()
            .chain(&de_rosa)
            .all(|f| !f.texto.contains("secreto")),
        "sin filas, nadie"
    );
}

#[tokio::test]
async fn la_busqueda_usa_cinco_por_defecto_y_nunca_mas_de_veinte() {
    // Aceptación: 025-R12
    let m = mundo();
    for n in 1..=21 {
        let d = pedido(&format!("guia-{n}"), "Delegar tareas", vec![ROL_MARKETING]);
        m.comandos.subir(&coordinacion(), A, d).await.unwrap();
    }
    vaciar(&m).await;
    for (pedido, esperado) in [(0, 5), (2, 2), (u16::MAX, 20)] {
        let r = m
            .busqueda
            .buscar_similares(A, JUAN, None, "Delegar tareas", pedido)
            .await
            .unwrap();
        assert_eq!(r.len(), esperado);
    }
}

#[tokio::test]
async fn si_se_revoca_el_rol_mientras_se_calcula_el_vector_no_se_entrega_nada() {
    // Seguridad: un rol válido al comenzar la llamada de embeddings puede haberse revocado al terminar.
    struct Revocado(std::sync::atomic::AtomicBool);

    impl RolesDeDocumentos for Revocado {
        /// La búsqueda solo pide el rol de una persona, nunca la lista de la empresa.
        async fn ids_de_roles(&self, _: EmpresaId) -> Result<Vec<RolId>, ErrorAlmacen> {
            Ok(Vec::new())
        }

        /// La persona pierde el rol después de la primera consulta.
        async fn rol_activo(&self, _: EmpresaId, _: UsuarioId) -> Result<Option<RolId>, ErrorAlmacen> {
            Ok(self
                .0
                .swap(false, std::sync::atomic::Ordering::SeqCst)
                .then_some(ROL_MARKETING))
        }
    }
    let m = mundo();
    tres_documentos_listos(&m).await;
    let busqueda = ServicioRecuperacion::nuevo(m.vectores, Revocado(true.into()), m.almacen);
    assert!(
        busqueda
            .buscar_similares(A, JUAN, None, "Delegar tareas", 5)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn sin_rol_activo_no_se_llama_a_ningun_modelo_ni_se_entrega_nada() {
    // Aceptación: 025-R6
    // Seguridad: una persona suspendida o de otra empresa no recibe documentos, y su pregunta ni sale hacia el proveedor.
    let m = mundo();
    tres_documentos_listos(&m).await;
    let antes = m.vectores.pedidos.lock().unwrap().len();
    for (empresa, quien) in [(A, SUSPENDIDO), (B, JUAN)] {
        let r = m
            .busqueda
            .buscar_similares(empresa, quien, None, "delegar tareas", 5)
            .await
            .unwrap();
        assert!(r.is_empty());
    }
    let r = m.busqueda.buscar_similares(A, JUAN, None, "  ", 5).await.unwrap();
    assert!(r.is_empty(), "una pregunta vacía tampoco");
    assert_eq!(
        m.vectores.pedidos.lock().unwrap().len(),
        antes,
        "ninguna llamada al modelo"
    );
}

#[tokio::test]
async fn un_documento_archivado_sale_de_la_busqueda_de_inmediato() {
    // Aceptación: 025-R13
    let m = mundo();
    tres_documentos_listos(&m).await;
    let id = m.almacen.docs.lock().unwrap()[0].0;
    m.comandos.archivar(&coordinacion(), A, id).await.unwrap();
    let r = m
        .busqueda
        .buscar_similares(A, JUAN, None, "delegar tareas", 5)
        .await
        .unwrap();
    assert!(r.is_empty());
}

#[tokio::test]
async fn si_no_hay_ruta_de_embeddings_la_busqueda_lo_dice() {
    let m = mundo();
    tres_documentos_listos(&m).await;
    *m.vectores.fallas.lock().unwrap() = vec![ErrorIa::SinRuta];
    assert_eq!(
        m.busqueda
            .buscar_similares(A, JUAN, None, "delegar tareas", 5)
            .await,
        Err(ErrorIa::SinRuta)
    );
}
