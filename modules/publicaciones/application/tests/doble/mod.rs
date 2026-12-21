//! Dobles en memoria de todos los puertos del arnés, con el mismo contrato que los adaptadores reales (LSP). Cada doble
//! guarda su estado detrás de un `Arc<Mutex<…>>` y es `Clone`: la prueba se queda con una copia para mirar qué pasó. El
//! modelo es un guion: respuestas fijas por prompt, en orden, y un registro de cada llamada.
#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use kernel::{Actor, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, Membresia, Permiso, UsuarioId};
use publicaciones_application::ports::outbound::*;
use publicaciones_domain::{Estado, Formato, Laminas, Plataforma, Publicacion, ReglaRed};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

pub const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xE1));
pub const OTRA_EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xE2));
pub const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0xA1));
pub const PERSONA: Uuid = Uuid::from_u128(0xC1);

/// Los permisos de publicaciones con los que nace cada rol base, y solo esos: los casos de uso miran `actor.puede`, y el
/// reparto inicial completo ya lo prueba `usuarios`. Los cuatro roles de marketing y gerencia piden y ven; Atención al
/// cliente, ninguno.
pub fn permisos_de(rol: &str) -> Vec<Permiso> {
    match rol {
        "Marketing" | "Coordinación de marketing" | "Gerencia" | "Administrador" => {
            vec![Permiso::PublicacionesPedir, Permiso::PublicacionesVer]
        }
        _ => Vec::new(),
    }
}

/// Un actor con el rol base `rol` activo en `empresa`, con los permisos con los que nace ese rol ([`permisos_de`]).
pub fn actor(rol: &str, empresa: EmpresaId) -> Actor {
    actor_con(rol, empresa, permisos_de(rol))
}

/// Un actor con un rol activo en `empresa` y justo los permisos dados: así se prueba lo que el Administrador le quita o le
/// suma a un rol.
pub fn actor_con(rol: &str, empresa: EmpresaId, permisos: Vec<Permiso>) -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(PERSONA)),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa,
            rol: rol.into(),
            permisos,
            marcas: None,
            activa: true,
        }],
    }
}

/// Los permisos iniciales del rol base `rol` sin `quitado`: lo que queda cuando el Administrador se lo quita al rol.
pub fn permisos_sin(rol: &str, quitado: Permiso) -> Vec<Permiso> {
    permisos_de(rol).into_iter().filter(|p| *p != quitado).collect()
}

/// Los permisos iniciales del rol base `rol` más `dado`: lo que queda cuando el Administrador se lo suma al rol.
pub fn permisos_con(rol: &str, dado: Permiso) -> Vec<Permiso> {
    let mut permisos = permisos_de(rol);
    permisos.push(dado);
    permisos
}

/// La marca de ejemplo: activa, con hashtag y sin plantilla de `render`.
pub fn marca() -> MarcaDeTrabajo {
    MarcaDeTrabajo {
        id: MARCA,
        nombre: "Escuela Renaser".into(),
        nombre_corto: "Escuela".into(),
        color: "#c8102e".into(),
        hashtag: Some("#EscuelaRenaser".into()),
        plantilla_render: None,
        activa: true,
    }
}

// ---------------------------------------------------------------- prompts

/// Prompts de prueba: el texto de cada clave es su nombre del registro (así el modelo guionado sabe cuál le llegó), con
/// huecos en los de imagen para comprobar que se rellenan.
#[derive(Clone, Default)]
pub struct PromptsDoble;

impl Prompts for PromptsDoble {
    fn vigente(&self, clave: ClavePrompt) -> PromptVigente {
        let texto = match clave {
            ClavePrompt::LaminaVisual => "slide_visual {{n}}/{{total}} «{{headline}}» {{fix_block}}",
            ClavePrompt::ImagenVisual => "image_visual {{visual_brief}}",
            ClavePrompt::FlyerVisual => {
                "flyer_visual {{format_label}} {{text_block}} {{layout_block}} {{fix_block}}"
            }
            otro => otro.clave_del_registro(),
        };
        PromptVigente {
            clave,
            version: "t",
            texto,
            esquema_json: Some("{}"),
        }
    }
}

// ----------------------------------------------------------------- modelo

#[derive(Default)]
struct EstadoModelo {
    redacciones: HashMap<String, VecDeque<Result<String, ErrorModelo>>>,
    juicios: HashMap<String, VecDeque<Result<String, ErrorModelo>>>,
    pinturas: VecDeque<Result<Vec<u8>, ErrorModelo>>,
    llamadas: Vec<String>,
    /// Los encargos de texto recibidos, con el prompt al que fueron.
    encargos: Vec<(String, String)>,
    prompts_de_imagen: Vec<String>,
    referencias_por_imagen: Vec<usize>,
    /// Las tareas para las que la empresa NO tiene ruta (por defecto, ninguna: tiene todas).
    sin_ruta: Vec<TareaDeModelo>,
    /// Cuántas veces se preguntó por una ruta.
    consultas_de_ruta: usize,
}

/// El modelo guionado: respuestas por prompt en el orden en que se cargan. Sin respuesta cargada, falla con `Proveedor`.
#[derive(Clone, Default)]
pub struct ModeloGuionado(Arc<Mutex<EstadoModelo>>);

impl ModeloGuionado {
    /// Quita la ruta de IA de `tarea`: `tiene_ruta` responde `false`, como una empresa sin esa conexión.
    pub fn sin_ruta_para(&self, tarea: TareaDeModelo) -> &Self {
        self.0.lock().unwrap().sin_ruta.push(tarea);
        self
    }

    /// Cuántas veces se preguntó si había ruta.
    pub fn consultas_de_ruta(&self) -> usize {
        self.0.lock().unwrap().consultas_de_ruta
    }

    /// Carga la siguiente respuesta de texto del prompt `clave`.
    pub fn redactar(&self, clave: ClavePrompt, r: Result<&str, ErrorModelo>) -> &Self {
        self.0
            .lock()
            .unwrap()
            .redacciones
            .entry(clave.clave_del_registro().into())
            .or_default()
            .push_back(r.map(str::to_owned));
        self
    }

    /// Carga el siguiente informe del juez del prompt `clave`.
    pub fn juzgar(&self, clave: ClavePrompt, r: Result<&str, ErrorModelo>) -> &Self {
        self.0
            .lock()
            .unwrap()
            .juicios
            .entry(clave.clave_del_registro().into())
            .or_default()
            .push_back(r.map(str::to_owned));
        self
    }

    /// Carga la siguiente imagen (o fallo).
    pub fn pintar(&self, r: Result<Vec<u8>, ErrorModelo>) -> &Self {
        self.0.lock().unwrap().pinturas.push_back(r);
        self
    }

    /// Cuántas llamadas recibió, de cualquier tipo.
    pub fn total_de_llamadas(&self) -> usize {
        self.0.lock().unwrap().llamadas.len()
    }

    /// Cuántas veces se le pidió texto del prompt `clave`.
    pub fn llamadas_de(&self, clave: ClavePrompt) -> usize {
        let n = clave.clave_del_registro();
        self.0
            .lock()
            .unwrap()
            .llamadas
            .iter()
            .filter(|l| l.as_str() == n)
            .count()
    }

    /// El encargo (JSON) de la primera llamada de texto al prompt `clave`, si la hubo.
    pub fn encargo_de(&self, clave: ClavePrompt) -> Option<String> {
        let n = clave.clave_del_registro();
        self.0
            .lock()
            .unwrap()
            .encargos
            .iter()
            .find(|(c, _)| c.as_str() == n)
            .map(|(_, e)| e.clone())
    }

    /// Los prompts de imagen que recibió, en orden.
    pub fn prompts_de_imagen(&self) -> Vec<String> {
        self.0.lock().unwrap().prompts_de_imagen.clone()
    }

    /// Cuántas referencias llevó cada pedido de imagen.
    pub fn referencias(&self) -> Vec<usize> {
        self.0.lock().unwrap().referencias_por_imagen.clone()
    }
}

impl RedactarTexto for ModeloGuionado {
    async fn redactar(&self, empresa: EmpresaId, pedido: PedidoRedaccion) -> Result<String, ErrorModelo> {
        assert_eq!(empresa, EMPRESA, "la IA se pide con la empresa del pedido");
        let mut e = self.0.lock().unwrap();
        e.llamadas.push(pedido.instrucciones.clone());
        e.encargos
            .push((pedido.instrucciones.clone(), pedido.encargo.clone()));
        e.redacciones
            .get_mut(&pedido.instrucciones)
            .and_then(VecDeque::pop_front)
            .unwrap_or(Err(ErrorModelo::Proveedor))
    }
}

impl JuzgarImagen for ModeloGuionado {
    async fn juzgar(&self, _: EmpresaId, pedido: PedidoJuicio) -> Result<String, ErrorModelo> {
        let mut e = self.0.lock().unwrap();
        e.llamadas.push(format!("juez:{}", pedido.instrucciones));
        e.juicios
            .get_mut(&pedido.instrucciones)
            .and_then(VecDeque::pop_front)
            .unwrap_or(Err(ErrorModelo::Proveedor))
    }
}

impl PintarImagen for ModeloGuionado {
    async fn pintar(&self, _: EmpresaId, pedido: PedidoPintura) -> Result<Vec<u8>, ErrorModelo> {
        let mut e = self.0.lock().unwrap();
        e.llamadas.push("pintar".into());
        e.prompts_de_imagen.push(pedido.prompt);
        e.referencias_por_imagen.push(pedido.referencias.len());
        e.pinturas.pop_front().unwrap_or(Err(ErrorModelo::Proveedor))
    }
}

impl ComprobarRutas for ModeloGuionado {
    async fn tiene_ruta(
        &self,
        _: EmpresaId,
        _: Option<MarcaId>,
        tarea: TareaDeModelo,
    ) -> Result<bool, ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        e.consultas_de_ruta += 1;
        Ok(!e.sin_ruta.contains(&tarea))
    }
}

// -------------------------------------------------------------- escritura

/// Lo que el doble de escritura guarda de una publicación.
#[derive(Clone)]
pub struct Guardada {
    pub nueva: PublicacionNueva,
    pub archivos: BTreeMap<u16, Uuid>,
    pub estado: Estado,
}

#[derive(Default)]
struct EstadoEscritura {
    publicaciones: HashMap<Uuid, Guardada>,
    auditorias: Vec<DatosAuditoria>,
}

/// Escritura en memoria: cumple los mismos contratos que `EscrituraPublicacionesPg` (idempotente por id, solo borrador).
#[derive(Clone, Default)]
pub struct EscrituraMem(Arc<Mutex<EstadoEscritura>>);

impl EscrituraMem {
    pub fn publicaciones(&self) -> Vec<Guardada> {
        self.0.lock().unwrap().publicaciones.values().cloned().collect()
    }
    pub fn auditorias(&self) -> Vec<DatosAuditoria> {
        self.0.lock().unwrap().auditorias.clone()
    }
    /// Pone una publicación ya existente, como si un intento anterior la hubiera creado.
    pub fn sembrar(&self, nueva: PublicacionNueva, estado: Estado) {
        self.0.lock().unwrap().publicaciones.insert(
            nueva.id.valor(),
            Guardada {
                nueva,
                archivos: BTreeMap::new(),
                estado,
            },
        );
    }
}

impl GuardarPublicacion for EscrituraMem {
    async fn guardar(&self, nueva: &PublicacionNueva) -> Result<bool, ErrorGuardarPublicacion> {
        let mut e = self.0.lock().unwrap();
        if e.publicaciones.contains_key(&nueva.id.valor()) {
            return Ok(false);
        }
        if let Some(a) = &nueva.auditoria {
            e.auditorias.push(a.clone());
        }
        e.publicaciones.insert(
            nueva.id.valor(),
            Guardada {
                nueva: nueva.clone(),
                archivos: BTreeMap::new(),
                estado: Estado::Borrador,
            },
        );
        Ok(true)
    }
}

impl GuardarArchivoDeLamina for EscrituraMem {
    async fn asignar(
        &self,
        _: EmpresaId,
        publicacion: PublicacionId,
        orden: u16,
        archivo: Uuid,
        auditoria: Option<&DatosAuditoria>,
    ) -> Result<(), ErrorGuardarLamina> {
        let mut e = self.0.lock().unwrap();
        let g = e
            .publicaciones
            .get_mut(&publicacion.valor())
            .ok_or(ErrorGuardarLamina::NoExiste)?;
        if g.estado != Estado::Borrador {
            return Err(ErrorGuardarLamina::NoEsBorrador);
        }
        g.archivos.insert(orden, archivo);
        if let Some(a) = auditoria {
            e.auditorias.push(a.clone());
        }
        Ok(())
    }
}

impl DejarPorAprobar for EscrituraMem {
    async fn dejar_por_aprobar(
        &self,
        _: EmpresaId,
        id: PublicacionId,
        auditoria: Option<&DatosAuditoria>,
    ) -> Result<(), ErrorEnviarAprobacion> {
        let mut e = self.0.lock().unwrap();
        let g = e
            .publicaciones
            .get_mut(&id.valor())
            .ok_or(ErrorEnviarAprobacion::NoExiste)?;
        let reconstruida = reconstruir(g);
        reconstruida.enviar_a_aprobacion()?;
        g.estado = Estado::PorAprobar;
        if let Some(a) = auditoria {
            e.auditorias.push(a.clone());
        }
        Ok(())
    }
}

/// La publicación como entidad, con las láminas que ya tienen archivo marcadas.
fn reconstruir(g: &Guardada) -> Publicacion {
    let p = &g.nueva.publicacion;
    let laminas = p
        .laminas()
        .iter()
        .map(|l| {
            if g.archivos.contains_key(&l.orden()) {
                l.clone().con_archivo()
            } else {
                l.clone()
            }
        })
        .collect();
    Publicacion::reconstruir(
        p.formato(),
        p.proporcion(),
        p.titulo().to_owned(),
        p.texto().to_owned(),
        p.hashtags().clone(),
        Laminas::nuevas(laminas).unwrap(),
        g.estado,
    )
}

impl CargarPublicacion for EscrituraMem {
    async fn cargar(
        &self,
        _: EmpresaId,
        id: PublicacionId,
    ) -> Result<Option<PublicacionCargada>, ErrorAlmacen> {
        let e = self.0.lock().unwrap();
        Ok(e.publicaciones.get(&id.valor()).map(|g| PublicacionCargada {
            id,
            empresa: g.nueva.empresa,
            marca: g.nueva.marca,
            autor: g.nueva.autor,
            campana: None,
            publicacion: reconstruir(g),
            archivos: g
                .archivos
                .iter()
                .map(|(o, a)| ArchivoDeLamina {
                    orden: *o,
                    archivo: *a,
                })
                .collect(),
        }))
    }
}

// ------------------------------------------------------------------ otros

/// Reglas de red por (plataforma, formato).
#[derive(Clone, Default)]
pub struct ReglasMem(Arc<Mutex<HashMap<(Plataforma, Formato), ReglaRed>>>);

impl ReglasMem {
    /// Instagram con tope de hashtags y caracteres para los tres formatos.
    pub fn instagram(max_hashtags: usize, max_caracteres: usize) -> Self {
        let r = Self::default();
        for f in [Formato::Carrusel, Formato::Imagen, Formato::Flyer] {
            r.0.lock().unwrap().insert(
                (Plataforma::Instagram, f),
                ReglaRed::nueva(Plataforma::Instagram, max_hashtags, max_caracteres).unwrap(),
            );
        }
        r
    }
}

impl CargarReglaRed for ReglasMem {
    async fn regla(
        &self,
        _: EmpresaId,
        _: MarcaId,
        plataforma: Plataforma,
        formato: Formato,
    ) -> Result<Option<ReglaRed>, ErrorAlmacen> {
        Ok(self.0.lock().unwrap().get(&(plataforma, formato)).copied())
    }
}

/// Archivos en memoria: el mismo contenido da el mismo id.
#[derive(Clone, Default)]
pub struct ArchivosMem(Arc<Mutex<Vec<Vec<u8>>>>);

impl ArchivosMem {
    pub fn guardados(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

impl GuardarImagen for ArchivosMem {
    async fn guardar(
        &self,
        _: EmpresaId,
        bytes: Vec<u8>,
        tipo_mime: &str,
        _: Option<Uuid>,
    ) -> Result<Uuid, ErrorGuardarImagen> {
        assert_eq!(tipo_mime, "image/png");
        let mut g = self.0.lock().unwrap();
        let i = g.iter().position(|b| *b == bytes).unwrap_or_else(|| {
            g.push(bytes);
            g.len() - 1
        });
        Ok(Uuid::from_u128(0xF000 + i as u128))
    }
}

/// `render` falso: devuelve lo que se le cargue y recuerda los pedidos.
#[derive(Clone, Default)]
pub struct RenderDoble {
    laminas: Arc<Mutex<Option<Result<ResultadoRender, ErrorRender>>>>,
    flyer: Arc<Mutex<Option<Result<ResultadoRender, ErrorRender>>>>,
    pub pedidos_laminas: Arc<Mutex<Vec<PedidoLaminas>>>,
    pub pedidos_flyer: Arc<Mutex<Vec<PedidoFlyer>>>,
}

impl RenderDoble {
    pub fn con_laminas(self, r: Result<ResultadoRender, ErrorRender>) -> Self {
        *self.laminas.lock().unwrap() = Some(r);
        self
    }
    pub fn con_flyer(self, r: Result<ResultadoRender, ErrorRender>) -> Self {
        *self.flyer.lock().unwrap() = Some(r);
        self
    }
}

/// Un resultado de render correcto con `n` imágenes.
pub fn render_ok(n: u32) -> ResultadoRender {
    ResultadoRender {
        correcto: true,
        laminas: (1..=n)
            .map(|i| ImagenRenderizada {
                numero: i,
                ancho: 1080,
                alto: 1350,
                png: vec![9, i as u8],
                correcta: true,
            })
            .collect(),
        problemas: vec![],
    }
}

impl Render for RenderDoble {
    async fn laminas(&self, pedido: &PedidoLaminas) -> Result<ResultadoRender, ErrorRender> {
        self.pedidos_laminas.lock().unwrap().push(pedido.clone());
        self.laminas
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Err(ErrorRender::NoDisponible))
    }
    async fn flyer(&self, pedido: &PedidoFlyer) -> Result<ResultadoRender, ErrorRender> {
        self.pedidos_flyer.lock().unwrap().push(pedido.clone());
        self.flyer
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Err(ErrorRender::NoDisponible))
    }
}

/// La biblioteca falsa.
#[derive(Clone, Default)]
pub struct FuentesDoble {
    pub candidatas: Vec<FuenteCandidata>,
    pub usadas: Arc<Mutex<Vec<(MarcaId, String)>>>,
}

impl FuentesDoble {
    pub fn con(candidatas: Vec<FuenteCandidata>) -> Self {
        Self {
            candidatas,
            usadas: Arc::default(),
        }
    }
}

impl BuscarFuentes for FuentesDoble {
    async fn buscar(
        &self,
        _: EmpresaId,
        _: kernel::UsuarioId,
        _: MarcaId,
        _: &str,
        _: Option<&str>,
    ) -> Result<Vec<FuenteCandidata>, ErrorAlmacen> {
        Ok(self.candidatas.clone())
    }
    async fn marcar_usada(&self, _: EmpresaId, marca: MarcaId, fuente_id: &str) -> Result<(), ErrorAlmacen> {
        self.usadas.lock().unwrap().push((marca, fuente_id.to_owned()));
        Ok(())
    }
}

/// Una fuente de ejemplo con un pasaje largo (más de 20 caracteres, para poder citarlo).
pub fn fuente() -> FuenteCandidata {
    FuenteCandidata {
        fuente_id: "s1".into(),
        fragmento: 4,
        titulo: "Clase de precios".into(),
        tematica: Some("precios".into()),
        enlace: None,
        contenido: "Tu precio dice quién eres y a quién le hablas en el mercado.".into(),
    }
}

/// La marca falsa (y el estado de la empresa).
#[derive(Clone)]
pub struct MarcasDoble {
    pub marca: Option<MarcaDeTrabajo>,
    pub empresa_activa: Option<bool>,
}

impl Default for MarcasDoble {
    fn default() -> Self {
        Self {
            marca: Some(marca()),
            empresa_activa: Some(true),
        }
    }
}

impl LeerMarca for MarcasDoble {
    async fn marca(&self, empresa: EmpresaId, id: MarcaId) -> Result<Option<MarcaDeTrabajo>, ErrorAlmacen> {
        // Una marca solo existe en su empresa.
        Ok(self.marca.clone().filter(|m| empresa == EMPRESA && m.id == id))
    }
}

impl EstadoDeEmpresa for MarcasDoble {
    async fn esta_activa(&self, empresa: EmpresaId) -> Result<Option<bool>, ErrorAlmacen> {
        Ok(self.empresa_activa.filter(|_| empresa == EMPRESA))
    }
}

/// Las marcas que ve cada persona (spec 019): siempre las mismas, y anota a quién se le preguntó. Sin más, ve todas.
#[derive(Clone)]
pub struct VisiblesDoble {
    marcas: MarcasVisibles,
    preguntas: Arc<Mutex<Vec<(EmpresaId, UsuarioId)>>>,
}

impl Default for VisiblesDoble {
    fn default() -> Self {
        Self::con(MarcasVisibles::Todas)
    }
}

impl VisiblesDoble {
    /// Una persona que ve justo esas marcas.
    pub fn con(marcas: MarcasVisibles) -> Self {
        Self {
            marcas,
            preguntas: Arc::default(),
        }
    }

    /// A quién se le preguntó, en orden.
    pub fn preguntas(&self) -> Vec<(EmpresaId, UsuarioId)> {
        self.preguntas.lock().unwrap().clone()
    }
}

impl LeerMarcasVisibles for VisiblesDoble {
    async fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.preguntas.lock().unwrap().push((empresa, usuario));
        Ok(self.marcas.clone())
    }
}

/// Hora e ids: la hora avanza `paso_segundos` en cada lectura; los ids son 1, 2, 3…
#[derive(Clone)]
pub struct EntornoDoble {
    ahora: Arc<Mutex<OffsetDateTime>>,
    paso_segundos: i64,
    ids: Arc<Mutex<u128>>,
}

impl EntornoDoble {
    pub fn nuevo(paso_segundos: i64) -> Self {
        Self {
            ahora: Arc::new(Mutex::new(
                OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000),
            )),
            paso_segundos,
            ids: Arc::new(Mutex::new(0x1000)),
        }
    }
}

impl Reloj for EntornoDoble {
    fn ahora(&self) -> OffsetDateTime {
        let mut a = self.ahora.lock().unwrap();
        let hoy = *a;
        *a += time::Duration::seconds(self.paso_segundos);
        hoy
    }
}

impl NuevoId for EntornoDoble {
    fn nuevo(&self) -> Uuid {
        let mut i = self.ids.lock().unwrap();
        *i += 1;
        Uuid::from_u128(*i)
    }
}

/// La cola en memoria: clave idempotente, un registro de cómo se cerró cada trabajo.
#[derive(Default)]
struct EstadoCola {
    por_clave: HashMap<String, Uuid>,
    pendientes: VecDeque<TrabajoPedido>,
    encolados: Vec<NuevoPedido>,
    cierres: Vec<String>,
    resultados: Vec<String>,
    /// (trabajo, publicación) de cada `vincular` que se hizo.
    vinculos: Vec<(Uuid, Uuid)>,
    /// Si está, `vincular` devuelve este error en vez de conectar.
    falla_vincular: Option<ErrorAlmacen>,
}

#[derive(Clone, Default)]
pub struct ColaMem(Arc<Mutex<EstadoCola>>);

impl ColaMem {
    pub fn encolados(&self) -> Vec<NuevoPedido> {
        self.0.lock().unwrap().encolados.clone()
    }
    /// Cómo se cerró cada trabajo: `terminado`, `fallido:<motivo>` o `espera`.
    pub fn cierres(&self) -> Vec<String> {
        self.0.lock().unwrap().cierres.clone()
    }
    pub fn resultados(&self) -> Vec<String> {
        self.0.lock().unwrap().resultados.clone()
    }
    /// A qué publicación se conectó cada trabajo: (trabajo, publicación).
    pub fn vinculos(&self) -> Vec<(Uuid, Uuid)> {
        self.0.lock().unwrap().vinculos.clone()
    }
    /// Hace que conectar el trabajo con su publicación falle con ese error del almacén.
    pub fn fallar_al_vincular(&self, error: ErrorAlmacen) {
        self.0.lock().unwrap().falla_vincular = Some(error);
    }
    /// Deja un trabajo listo para tomar, en su primer intento.
    pub fn poner(&self, empresa: EmpresaId, entrada: String) {
        self.poner_en_intento(empresa, entrada, 1);
    }
    /// Deja un trabajo listo para tomar, como si ya se hubiera tomado `intento - 1` veces antes (esperas de cupo).
    pub fn poner_en_intento(&self, empresa: EmpresaId, entrada: String, intento: i16) {
        let mut e = self.0.lock().unwrap();
        let n = e.pendientes.len() as u128 + 1;
        e.pendientes.push_back(TrabajoPedido {
            id: Uuid::from_u128(0xD000 + n),
            empresa,
            entrada,
            intento,
        });
    }
    /// Quita los trabajos pendientes (los que dejó `poner`).
    pub fn vaciar(&self) {
        self.0.lock().unwrap().pendientes.clear();
    }
    /// Pasa lo encolado a pendiente, como si el trabajador lo viera.
    pub fn liberar(&self) {
        let mut e = self.0.lock().unwrap();
        let nuevos: Vec<TrabajoPedido> = e
            .encolados
            .iter()
            .zip(0xD100u128..)
            .map(|(p, i)| TrabajoPedido {
                id: Uuid::from_u128(i),
                empresa: p.empresa,
                entrada: p.entrada.clone(),
                intento: 1,
            })
            .collect();
        e.pendientes.extend(nuevos);
    }
}

impl ColaPedidos for ColaMem {
    async fn encolar(&self, pedido: NuevoPedido) -> Result<Uuid, ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        if let Some(id) = e.por_clave.get(&pedido.clave) {
            return Ok(*id);
        }
        let id = Uuid::from_u128(0xD100 + e.encolados.len() as u128);
        e.por_clave.insert(pedido.clave.clone(), id);
        e.encolados.push(pedido);
        Ok(id)
    }
    async fn tomar_siguiente(&self) -> Result<Option<TrabajoPedido>, ErrorAlmacen> {
        Ok(self.0.lock().unwrap().pendientes.pop_front())
    }
    async fn vincular(&self, trabajo: &TrabajoPedido, publicacion: Uuid) -> Result<(), ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        if let Some(error) = e.falla_vincular.clone() {
            return Err(error);
        }
        // Como la base: repetirlo con la misma publicación no duplica nada.
        if !e.vinculos.contains(&(trabajo.id, publicacion)) {
            e.vinculos.push((trabajo.id, publicacion));
        }
        Ok(())
    }
    async fn terminar(&self, _: &TrabajoPedido, resultado: String) -> Result<(), ErrorAlmacen> {
        let mut e = self.0.lock().unwrap();
        e.cierres.push("terminado".into());
        e.resultados.push(resultado);
        Ok(())
    }
    async fn fallar(&self, _: &TrabajoPedido, motivo: MotivoFallo) -> Result<(), ErrorAlmacen> {
        self.0.lock().unwrap().cierres.push(format!("fallido:{motivo:?}"));
        Ok(())
    }
    async fn esperar_cupo(&self, _: &TrabajoPedido, _: OffsetDateTime) -> Result<(), ErrorAlmacen> {
        self.0.lock().unwrap().cierres.push("espera".into());
        Ok(())
    }
}

/// Las personas: el actor de cada usuario, con los roles de hoy.
#[derive(Clone, Default)]
pub struct ActoresDoble(pub Arc<Mutex<HashMap<Uuid, Actor>>>);

impl ActoresDoble {
    pub fn con(self, usuario: Uuid, actor: Actor) -> Self {
        self.0.lock().unwrap().insert(usuario, actor);
        self
    }
}

impl ResolverActor for ActoresDoble {
    async fn actor_de(&self, usuario: Uuid) -> Result<Option<Actor>, ErrorAlmacen> {
        Ok(self.0.lock().unwrap().get(&usuario).cloned())
    }
}

/// Los avisos a Coordinación, anotados.
#[derive(Clone, Default)]
pub struct AvisosDoble(pub Arc<Mutex<Vec<MotivoAviso>>>);

impl AvisarCoordinacion for AvisosDoble {
    async fn avisar(&self, _: EmpresaId, motivo: MotivoAviso) -> Result<(), ErrorAlmacen> {
        self.0.lock().unwrap().push(motivo);
        Ok(())
    }
}

/// La auditoría de pedidos, anotada.
#[derive(Clone, Default)]
pub struct AuditoriaDoble(pub Arc<Mutex<Vec<(Uuid, DatosAuditoria)>>>);

impl AuditarPedido for AuditoriaDoble {
    async fn pedido_registrado(
        &self,
        _: EmpresaId,
        trabajo: Uuid,
        datos: &DatosAuditoria,
    ) -> Result<(), ErrorAlmacen> {
        self.0.lock().unwrap().push((trabajo, datos.clone()));
        Ok(())
    }
}

// ------------------------------------------------------------------ banco

use publicaciones_application::use_cases::{
    DatosEvento, EntradaTrabajo, Productor, Puertos, Topes, VERSION_ENTRADA,
};
use publicaciones_domain::ReglaLaminas;
use std::time::Duration;

/// El arnés armado con todos los dobles.
pub type ProductorDoble = Productor<
    EscrituraMem,
    ReglasMem,
    ModeloGuionado,
    ArchivosMem,
    RenderDoble,
    PromptsDoble,
    FuentesDoble,
    MarcasDoble,
    EntornoDoble,
>;

/// Los dobles de una prueba, con los valores de uso normal; la prueba cambia lo que necesite y llama a [`Banco::productor`].
#[derive(Clone)]
pub struct Banco {
    pub escritura: EscrituraMem,
    pub reglas: ReglasMem,
    pub modelo: ModeloGuionado,
    pub archivos: ArchivosMem,
    pub render: RenderDoble,
    pub fuentes: FuentesDoble,
    pub marcas: MarcasDoble,
    pub entorno: EntornoDoble,
    pub topes: Topes,
    pub laminas: ReglaLaminas,
}

impl Banco {
    pub fn nuevo() -> Self {
        Self {
            escritura: EscrituraMem::default(),
            reglas: ReglasMem::instagram(10, 2200),
            modelo: ModeloGuionado::default(),
            archivos: ArchivosMem::default(),
            render: RenderDoble::default(),
            fuentes: FuentesDoble::con(vec![fuente()]),
            marcas: MarcasDoble::default(),
            entorno: EntornoDoble::nuevo(1),
            topes: Topes {
                pasos: 50,
                imagenes: 20,
                tiempo: Duration::from_secs(3600),
            },
            laminas: ReglaLaminas::nueva(3, 10).unwrap(),
        }
    }

    pub fn productor(&self) -> ProductorDoble {
        Productor::nuevo(
            Puertos {
                escritura: self.escritura.clone(),
                reglas: self.reglas.clone(),
                modelos: self.modelo.clone(),
                archivos: self.archivos.clone(),
                render: self.render.clone(),
                prompts: PromptsDoble,
                fuentes: self.fuentes.clone(),
                marcas: self.marcas.clone(),
                entorno: self.entorno.clone(),
            },
            self.topes,
            self.laminas,
        )
    }
}

/// La entrada de un trabajo de ese formato, como la dejaría `pedir_publicacion`.
pub fn entrada(formato: &str) -> EntradaTrabajo {
    EntradaTrabajo {
        version: VERSION_ENTRADA,
        publicacion: Uuid::from_u128(0x1001),
        solicitado_por: PERSONA,
        marca: MARCA.valor(),
        formato: formato.into(),
        plataforma: "instagram".into(),
        tema: "Cómo fijar tu precio".into(),
        brief: None,
        laminas: None,
        evento: (formato == "flyer").then(evento),
        id_pedido: "pedido-1".into(),
    }
}

/// Un evento de ejemplo con todos sus datos.
pub fn evento() -> DatosEvento {
    DatosEvento {
        titulo: "Taller de precios".into(),
        fecha: Some("Sábado 20 de enero".into()),
        hora: Some("7:00 p. m.".into()),
        lugar: Some("Auditorio Renaser".into()),
        precio: Some("S/ 50".into()),
        ponente: None,
        inscripcion: None,
        tipo: Some("taller".into()),
        descripcion: None,
    }
}

// --------------------------------------------------------------- JSON

use serde_json::json;

/// El pasaje que el investigador copia (está dentro de [`fuente`]).
pub const FRAGMENTO: &str = "Tu precio dice quién eres y a quién le hablas";

pub fn json_fuente(fragmento: &str) -> String {
    json!({"source_id": "s1", "fragment": fragmento, "idea": "El precio comunica", "why": "es concreto",
           "angles": ["error común"], "coverage": "alta"})
    .to_string()
}

pub fn json_carrusel(laminas: usize) -> String {
    let slides: Vec<_> = (1..=laminas)
        .map(|n| json!({"n": n, "headline": format!("Título {n}"), "support": "Apoyo", "visual": "Escena de ejemplo",
                        "with_person": false, "person_pose": ""}))
        .collect();
    json!({"brand": "escuela_renaser", "publications": [{
        "label": "A", "angle": "error común", "hook": "Tu precio habla", "caption": "Cuerpo del texto de publicación.",
        "cta": "Guárdalo", "hashtags": ["Precios", "#gestión", "escuelarenaser", "x"], "slides": slides,
        "source": {"source_id": "s1", "title": "Clase", "fragment": FRAGMENTO, "use": "cita_literal"},
        "music": {}, "risk_flags": [], "trend_used": "", "editor_notes": ""}]})
    .to_string()
}

pub fn json_plantillas(laminas: usize) -> String {
    let mut slides = vec![
        json!({"type": "levels-cover", "title": "Portada **clave**", "subtitle": "Sub", "number": 0,
                                 "rows": [], "steps": [], "dark": false}),
    ];
    for n in 1..laminas {
        slides.push(json!({"type": "level", "number": n, "text": format!("Nivel {n}"), "detail": "Detalle", "cta": ""}));
    }
    json!({"family": "niveles", "title": "Niveles de precio", "slides": slides, "hook": "Hook", "caption": "Texto largo.",
           "cta": "Guarda", "hashtags": ["Precios"], "source": {"fragment": FRAGMENTO, "use": "adaptacion"}})
    .to_string()
}

pub fn json_post(red: &str) -> String {
    json!({"options": [{"label": "A", "concept": "Precio justo", "visual_brief": "Una balanza sobre una mesa",
        "variants": [{"platform": red, "format": "post", "hook": "Gancho", "caption": "Texto del post.", "cta": "Comenta",
                      "hashtags": ["Precios"], "alt_text": "", "structure": []}]}]})
    .to_string()
}

pub fn json_flyer() -> String {
    json!({"publications": [{"label": "A", "angle": "beneficio", "kicker": "¿Cobras lo justo?",
        "subtitle": "Aprende a fijar tu precio", "bullets": ["Costos claros", "Margen sano"], "cta_text": "Inscríbete",
        "visual": "Fondo cálido con textura", "person_pose": "", "hook": "Taller de precios",
        "caption": "Sábado 20 de enero · 7:00 p. m. · Auditorio Renaser · S/ 50. Te esperamos.", "cta": "Escríbenos",
        "hashtags": ["Precios"], "risk_flags": [], "trend_used": ""}]})
    .to_string()
}

pub fn juez_pasa() -> &'static str {
    r#"{"verdict":"pass","spelling_errors":[],"fix_instructions":""}"#
}

pub fn juez_falla(correccion: &str) -> String {
    json!({"verdict": "fail", "spelling_errors": ["palabra rara"], "fix_instructions": correccion})
        .to_string()
}

/// El informe del juez del flyer leyendo cada dato como debe ser.
pub fn juez_flyer(veredicto: &str, fecha_leida: &str, correccion: &str) -> String {
    json!({"verdict": veredicto, "fix_instructions": correccion, "critical_data": [
        {"field": "Título", "found": "Taller de precios"},
        {"field": "Fecha", "found": fecha_leida},
        {"field": "Hora", "found": "7:00 p. m."},
        {"field": "Lugar", "found": "Auditorio Renaser"},
        {"field": "Precio", "found": "S/ 50"}]})
    .to_string()
}

pub const PNG_A: &[u8] = &[1, 1, 1];
pub const PNG_B: &[u8] = &[2, 2, 2];
