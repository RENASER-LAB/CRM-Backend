//! Los puertos de salida de campañas: la empresa, las marcas de la persona, la hora y el azar (ARCH-05), los productos (ventas),
//! las cuentas y los Pixels (anuncios), los archivos, y la base: escribir (`GuardarCampanas`, cada cambio con su auditoría en la
//! misma transacción) y leer vistas (`LeerCampanas`).

use campanas_domain::{ConsentimientoDeLanding, DatosCampana, EstadoCampana, Etapa, Pregunta, Registro};
use kernel::{Autor, CampanaId, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, PreguntaId, UsuarioId};
use std::future::Future;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// El estado de una empresa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoEmpresa {
    Activa,
    Suspendida,
}

/// El estado de la empresa (por `empresas-api`).
pub trait ConsultaEmpresa: Send + Sync {
    fn estado(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Option<EstadoEmpresa>, ErrorAlmacen>> + Send;
}

/// Las marcas que ve una persona (por `usuarios-api`).
pub trait LeerMarcasVisibles: Send + Sync {
    fn marcas_visibles(
        &self,
        empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> impl Future<Output = Result<MarcasVisibles, ErrorAlmacen>> + Send;
}

/// La hora del sistema y el azar del código público: llegan de afuera para que el dominio no los pida (ARCH-05).
pub trait Entorno: Send + Sync {
    fn ahora(&self) -> OffsetDateTime;
    /// 5 bytes de azar del sistema operativo para el código público.
    fn azar_de_codigo(&self) -> [u8; 5];
}

/// Los productos de ventas, por `ventas-api`: de cada uno, su marca.
pub trait LeerProductos: Send + Sync {
    /// Una consulta para todas las campañas autorizadas de la página.
    fn agendas(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
    ) -> impl Future<Output = Result<crate::systeme::Agendas, ErrorAlmacen>> + Send;
    /// Lee en una sola llamada las sesiones vigentes del producto, con la hora de Lima.
    fn agenda(
        &self,
        empresa: EmpresaId,
        producto: Uuid,
    ) -> impl Future<Output = Result<crate::systeme::Agenda, ErrorAlmacen>> + Send {
        async move {
            Ok(self
                .agendas(empresa, &[producto])
                .await?
                .remove(&producto)
                .unwrap_or_default())
        }
    }

    /// La marca de cada producto de la empresa que existe (los demás no vienen), en un solo viaje.
    fn marcas_de(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
    ) -> impl Future<Output = Result<Vec<(Uuid, MarcaId)>, ErrorAlmacen>> + Send;
}

/// Una cuenta que anuncia, como la necesita campañas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CuentaDeCampana {
    pub conectada: bool,
    pub pixel: Option<Uuid>,
}

/// Un Pixel de Meta de la biblioteca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelDeCampana {
    pub marca: Option<MarcaId>,
    pub id_meta: String,
}

/// Las cuentas y los Pixels, por `anuncios-api`.
pub trait LeerAnuncios: Send + Sync {
    /// Cuentas con Pixel por defecto, para el paso de medición del listado.
    fn cuentas_con_pixel(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<Uuid>, ErrorAlmacen>> + Send;

    fn cuenta(
        &self,
        empresa: EmpresaId,
        cuenta: Uuid,
    ) -> impl Future<Output = Result<Option<CuentaDeCampana>, ErrorAlmacen>> + Send;

    /// Resuelve el Pixel explícito o predeterminado y su marca antes de encolar, sin pedir credenciales.
    fn pixel_de_registro(
        &self,
        empresa: EmpresaId,
        cuenta: Uuid,
        seleccion: Option<Uuid>,
    ) -> impl Future<Output = Result<Option<(Uuid, Option<MarcaId>)>, ErrorAlmacen>> + Send;

    fn pixel(
        &self,
        empresa: EmpresaId,
        recurso: Uuid,
    ) -> impl Future<Output = Result<Option<PixelDeCampana>, ErrorAlmacen>> + Send;
}

/// Por qué no se guardó un archivo.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorArchivo {
    #[error("el archivo no sirve: {0}")]
    Invalido(String),
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Procedencia de la regla de una respuesta con preguntas retiradas.
pub enum ReglaRetirada {
    Auditada(bool, Option<i16>),
    Mezcla,
    Paquete { archivo: Uuid, codigo: String },
    Manual,
}

/// Las páginas en `archivos`, por `archivos-api`.
pub trait ArchivosDePagina: Send + Sync {
    /// Inspecciona antes de guardar, sin aplicar las reglas del kit generado.
    fn validar_subida(
        &self,
        bytes: Vec<u8>,
        tipo: &'static str,
    ) -> impl Future<Output = Result<Vec<u8>, ErrorArchivo>> + Send;
    /// Guarda el HTML o el paquete de la página (idempotente por contenido) y devuelve su id.
    fn guardar_pagina(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo: &'static str,
        subido_por: Option<UsuarioId>,
    ) -> impl Future<Output = Result<Uuid, ErrorArchivo>> + Send;

    /// Solo las páginas públicas del paquete, sin las fuentes del diseñador.
    fn recurso(&self, bytes: Vec<u8>, tipo: String, ruta: &str) -> Option<(Vec<u8>, String)>;

    /// Solo verifica un archivo cuyo origen de generación ya acreditó el lector de campañas.
    fn regla_de_paquete(
        &self,
        empresa: EmpresaId,
        archivo: Uuid,
        codigo: String,
        preguntas: &[Pregunta],
        respondidas: Vec<Uuid>,
    ) -> impl Future<Output = Option<(bool, Option<i16>)>> + Send;

    /// Los bytes y el tipo del archivo; `None` si no existe en la empresa.
    fn leer(
        &self,
        empresa: EmpresaId,
        archivo: Uuid,
    ) -> impl Future<Output = Result<Option<(Vec<u8>, String)>, ErrorAlmacen>> + Send;
}

/// Una campaña nueva, ya validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaCampana {
    pub codigo: String,
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub datos: DatosCampana,
}

/// Lo que se guarda al editar una campaña: la versión leída, lo que nombra y sus datos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambioGuardado {
    pub version: i32,
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub datos: DatosCampana,
}

/// Un paso que completa una persona: quién, cuál, la página que aprueba (en el 5) y cuándo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasoCompletado {
    pub version_generada: Option<i32>,
    pub montaje: Option<crate::systeme::Aprobacion>,
    pub quien: UsuarioId,
    pub paso: campanas_domain::Clave,
    pub archivo: Option<Uuid>,
    pub ahora: OffsetDateTime,
}

/// La landing tal como se guarda (sin las preguntas, que van aparte).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosLanding {
    pub titular: String,
    pub descripcion: String,
    pub registro: Registro,
    pub link_pago: Option<String>,
    pub dominio_url: Option<String>,
    pub ruta_url: Option<String>,
    pub direccion: Option<String>,
    pub prefijo_eventos: Option<String>,
    pub etapas: Vec<Etapa>,
    pub filtro: bool,
    pub puntaje_minimo: Option<i16>,
    pub consentimiento: Option<ConsentimientoDeLanding>,
    pub pixel: Option<Uuid>,
}

/// El resultado pertenece al archivo leído al iniciar la revisión, aunque la página cambie antes de guardar.
pub struct RevisionDePagina {
    pub version_generada: Option<i32>,
    pub subida: Option<crate::systeme::Ronda>,
    pub trabajo: Option<Uuid>,
    pub huella_generacion: Option<String>,
    pub archivo: Uuid,
    pub estado: &'static str,
    pub huella: String,
    pub ahora: OffsetDateTime,
}

/// Asignación que se leyó con la empresa fijada. Un borrador todavía puede no tener archivo.
pub struct SitioAsignado {
    pub campana: CampanaId,
    pub codigo: String,
    pub ruta: String,
    pub producto: Uuid,
    pub estado: EstadoCampana,
    pub archivo: Option<Uuid>,
    pub montaje: Option<serde_json::Value>,
}

/// Una de las tres comprobaciones del paso 6.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Comprobacion {
    /// El CRM comprobó que sirve la página aprobada en su link.
    Abrio,
    /// El navegador abrió la portada con el enlace firmado del ensayo local.
    AbrioDominio {
        archivo: Uuid,
        dominio: String,
        ruta: String,
    },
    /// Una persona vio «Entró» en Meta.
    Meta(UsuarioId),
    /// Llegó una inscripción de prueba, desde ese dominio.
    Prueba(UsuarioId, Option<String>),
}

/// Por qué no se pudo guardar.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorGuardar {
    /// El código público ya existe: se reintenta con otro.
    #[error("código repetido")]
    CodigoRepetido,
    /// La campaña (o lo que nombra: producto, fecha, cuenta, Pixel) no existe en la empresa.
    #[error("no existe: {0}")]
    NoExiste(&'static str),
    /// La versión no es la actual.
    #[error("versión vieja")]
    Version,
    /// La regla del dominio no lo deja (datos de una campaña publicada, preguntas mal formadas…).
    #[error(transparent)]
    Regla(#[from] campanas_domain::ErrorCampanas),
    /// La dirección (dominio y ruta) ya es de otra landing.
    #[error("dirección repetida")]
    DireccionRepetida,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Escribe campañas y landings, cada cambio con su fila de `campanas.auditoria` en la misma transacción. Lo que depende del
/// estado (editar datos, preguntas, publicar) se decide BAJO el candado de la fila de la campaña (`SELECT … FOR UPDATE`).
pub trait GuardarCampanas: Send + Sync {
    /// Sustituye el documento del editor con control de versión sin alterar los archivos.
    fn guardar_ajustes(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        ajustes: &str,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// El descarte y su auditoría comparten la misma transacción bajo el candado de la campaña.
    fn descartar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        descarte: crate::systeme::Descarte,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;
    fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        creado_por: UsuarioId,
        c: &NuevaCampana,
    ) -> impl Future<Output = Result<CampanaId, ErrorGuardar>> + Send;

    /// Cambia los datos si sigue en borrador y la versión coincide; sube la versión.
    fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        cambio: &CambioGuardado,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Crea o cambia la landing y aplica a sus preguntas la regla de [`campanas_domain::plan_de_preguntas`] con el estado leído
    /// bajo el candado; sube la versión de la campaña.
    fn guardar_landing(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        landing: &DatosLanding,
        preguntas: &[(Option<PreguntaId>, Pregunta)],
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Deja `archivo` como la página vigente subida a mano; si es la misma, no cambia nada (`false`). Una página nueva deja la
    /// revisión vacía.
    fn entregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        anterior: Option<Uuid>,
        revision: &RevisionDePagina,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    fn subir_pagina(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        archivo: Uuid,
    ) -> impl Future<Output = Result<bool, ErrorGuardar>> + Send;

    /// Anota la revisión de la página vigente con su estado y la huella de hoy.
    fn revisar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        revision: &RevisionDePagina,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Completa el paso 4 (`enlace`) o el 5 (`aprobar`, que deja aprobada la página vigente `archivo`).
    fn completar_paso(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        paso: &PasoCompletado,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Marca una comprobación del paso 6 y, si quedan las tres después de la aprobación vigente, deja la landing Publicada.
    fn comprobar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        cual: &Comprobacion,
        ahora: OffsetDateTime,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Cambia el estado de la campaña (publicar o terminar) bajo el candado: la transición, la frase y la landing (página,
    /// Publicada y casilla) se leen ahí y se deciden con [`campanas_domain::falta_para_publicar`].
    fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        hacia: EstadoCampana,
        cuenta_conectada: bool,
    ) -> impl Future<Output = Result<(), ErrorGuardar>> + Send;

    /// Deja rastro de un registro con una marca de prueba vencida o ajena (actor `sistema`).
    fn anotar_marca_invalida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<(), ErrorAlmacen>> + Send;
}

/// Una campaña tal como se muestra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VistaCampana {
    pub id: CampanaId,
    pub codigo: String,
    pub nombre: String,
    pub estado: EstadoCampana,
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub frase: Option<String>,
    pub inicia_en: Option<Date>,
    pub termina_en: Option<Date>,
    pub plantilla_confirmacion: Option<String>,
    pub id_externo: Option<String>,
    pub version: i32,
    pub creado_en: OffsetDateTime,
}

/// La landing tal como se muestra, con lo que hace falta para calcular sus pasos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VistaLanding {
    pub ajustes: Option<String>,
    pub agenda: crate::systeme::Agenda,
    pub revisada_en: Option<OffsetDateTime>,
    pub montaje: Option<serde_json::Value>,
    pub datos: DatosLanding,
    pub origen: Option<String>,
    pub archivo: Option<Uuid>,
    pub archivo_aprobado: Option<Uuid>,
    pub publicada_en: Option<OffsetDateTime>,
    pub revision_estado: Option<String>,
    pub revision_huella: Option<String>,
    pub huella_guardada: Option<String>,
    /// Hay hallazgos bloqueantes abiertos en la página vigente.
    pub bloqueantes_abiertos: bool,
    pub abrio_en: Option<OffsetDateTime>,
    pub meta_visto_en: Option<OffsetDateTime>,
    pub prueba_en: Option<OffsetDateTime>,
    pub enlace_en: Option<OffsetDateTime>,
    pub aprobada_en: Option<OffsetDateTime>,
    pub preguntas: Vec<Pregunta>,
}

/// Filtros acumulables de la lista. La marca pedida nunca amplía las marcas del actor.
pub struct FiltroCampanas {
    pub estado: Option<EstadoCampana>,
    pub marca: Option<MarcaId>,
    pub cuenta: Option<Uuid>,
    pub buscar: Option<String>,
}

/// El vínculo y la declaración de un formulario en una sola lectura.
pub struct VistaFormulario {
    pub campana: CampanaId,
    pub producto: Uuid,
    pub codigo: String,
    pub consentimiento: Option<ConsentimientoDeLanding>,
}

/// Atribución del registro sin cargar el cuestionario, que se consulta al evaluar las respuestas.
pub struct VistaRegistro {
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub pixel: Option<Uuid>,
    pub codigo: String,
    pub plantilla_confirmacion: Option<String>,
    pub consentimiento: Option<ConsentimientoDeLanding>,
}

/// Lee vistas de campañas con la empresa fijada.
pub trait LeerCampanas: Send + Sync {
    /// Última página revisada de otro evento para comparar con la propuesta de la misma marca.
    fn ultimo_paquete(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        productos: &[Uuid],
    ) -> impl Future<Output = Result<Option<Uuid>, ErrorAlmacen>> + Send;
    /// Busca la regla anterior solo si las respuestas pertenecen al mismo cuestionario retirado.
    fn filtro_anterior(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        preguntas: &[Uuid],
        aprobada: Option<Uuid>,
    ) -> impl Future<Output = Result<ReglaRetirada, ErrorAlmacen>> + Send;
    /// Exige una asignación exacta. Solo un recurso pasivo puede escoger una subruta más específica.
    fn sitio(
        &self,
        empresa: EmpresaId,
        dominio: &str,
        rutas: &[String],
        pasivo: bool,
    ) -> impl Future<Output = Result<Option<SitioAsignado>, ErrorAlmacen>> + Send;

    /// Lee los hallazgos de una sola ronda, sin mezclar reintentos del mismo archivo.
    fn hallazgos(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        archivo: Uuid,
        ronda: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<serde_json::Value>, ErrorAlmacen>> + Send;
    /// Obtiene los datos de campaña y la declaración de su landing en la misma lectura.
    fn registro(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Option<VistaRegistro>, ErrorAlmacen>> + Send;

    /// Lee la atribución incluso sin página HTML.
    fn por_id_meta(
        &self,
        empresa: EmpresaId,
        externo: &str,
    ) -> impl Future<Output = Result<Option<VistaFormulario>, ErrorAlmacen>> + Send;
    /// Lee la confirmación de la transacción que actualizó el archivo.
    fn entregada(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        trabajo: Uuid,
    ) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
    /// Identificadores distintos para resolver las marcas en una sola consulta a ventas.
    fn productos_de_campanas(
        &self,
        empresa: EmpresaId,
    ) -> impl Future<Output = Result<Vec<Uuid>, ErrorAlmacen>> + Send;

    /// Lee la página de landings y preguntas juntas para no multiplicar las consultas por campaña.
    fn landings(
        &self,
        empresa: EmpresaId,
        ids: &[Uuid],
    ) -> impl Future<Output = Result<Vec<(Uuid, VistaLanding)>, ErrorAlmacen>> + Send;

    /// Hasta `limite` campañas de la empresa, de la más nueva a la más vieja, después de `despues`, con `estado` si se da.
    fn listar(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
        filtro: &FiltroCampanas,
        despues: Option<Uuid>,
        limite: i64,
    ) -> impl Future<Output = Result<Vec<VistaCampana>, ErrorAlmacen>> + Send;

    fn campana(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Option<VistaCampana>, ErrorAlmacen>> + Send;

    fn landing(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<Option<VistaLanding>, ErrorAlmacen>> + Send;

    /// La empresa y la campaña publicada de un código (política de lectura por código).
    fn ubicar_publica(
        &self,
        codigo: &str,
    ) -> impl Future<Output = Result<Option<(EmpresaId, CampanaId)>, ErrorAlmacen>> + Send;
}

/// Cuántos contactos distintos recibió la campaña de una marca, entre todos sus canales.
pub trait LeerAtribucion: Send + Sync {
    /// Cuenta cada contacto una vez aunque haya dejado varios leads.
    fn contactos_unicos(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        campana: CampanaId,
    ) -> impl Future<Output = Result<i64, ErrorAlmacen>> + Send;
}
