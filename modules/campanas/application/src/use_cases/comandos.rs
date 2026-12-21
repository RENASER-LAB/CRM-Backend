//! Los comandos de campañas: crear y editar la campaña, guardar su landing y cuestionario, subir la página, revisarla, completar
//! los pasos 4 y 5, las comprobaciones del paso 6, el enlace de prueba, publicar y terminar. Validan con el dominio, deciden el
//! permiso con [`decidir`] y guardan con [`GuardarCampanas`]; lo que depende del estado se decide bajo el candado de la campaña.

use super::error::ErrorDeCampanas;
use super::vista::{huella_actual, pasos_de};
use crate::acceso::{Uso, decidir, marca_visible};
use crate::ports::{
    ArchivosDePagina, CambioGuardado, Comprobacion, ConsultaEmpresa, DatosLanding, Entorno, ErrorGuardar,
    GuardarCampanas, LeerAnuncios, LeerCampanas, LeerMarcasVisibles, LeerProductos, NuevaCampana,
    PasoCompletado, VistaCampana, VistaLanding,
};
use campanas_domain::{
    Clave, CodigoPublico, ConsentimientoDeLanding, DatosCampana, ErrorCampanas, EstadoCampana, Etapa, Opcion,
    Pregunta, Registro, TipoPregunta, VIDA_SEGUNDOS, firmar_marca, validar_cuestionario, validar_etapas,
};
use kernel::{
    Actor, Autor, CampanaId, CanalConsentimiento, CoberturaConsentimiento, EmpresaId,
    FinalidadConsentimiento, MarcaId, Permiso, PreguntaId, UsuarioId,
};
use std::future::Future;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Cuántas veces se prueba otro código si el sorteado ya existe (40 bits: casi nunca hace falta).
const INTENTOS_DE_CODIGO: usize = 5;
/// Tope de una página HTML subida (R22).
pub const MAX_PAGINA: usize = 5 * 1024 * 1024;

/// Lo que llega para crear una campaña.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatosNuevaCampana {
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub nombre: String,
    pub frase: Option<String>,
    pub inicia_en: Option<Date>,
    pub termina_en: Option<Date>,
    pub plantilla_confirmacion: Option<String>,
    pub id_externo: Option<String>,
}

/// Lo que llega para editar una campaña: los mismos datos y la versión leída.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CambioDeCampana {
    pub version: i32,
    pub datos: DatosNuevaCampana,
}

pub use campanas_api::generacion::PedidoPregunta;

/// La casilla como llega: versión, texto y lo que cubre (finalidad, canal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoConsentimiento {
    pub version: String,
    pub texto: String,
    pub cubre: Vec<(String, String)>,
}

/// Lo que llega para guardar la landing (`PUT campanas/{c}/landing`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoLanding {
    pub version: i32,
    pub titular: String,
    pub descripcion: String,
    pub registro: String,
    pub link_pago: Option<String>,
    pub dominio_url: Option<String>,
    pub ruta_url: Option<String>,
    pub direccion: Option<String>,
    pub prefijo_eventos: Option<String>,
    pub etapas: Vec<(String, String)>,
    pub filtro: bool,
    pub puntaje_minimo: Option<i16>,
    pub consentimiento: Option<PedidoConsentimiento>,
    pub pixel_recurso_id: Option<Uuid>,
    pub preguntas: Vec<PedidoPregunta>,
}

/// El enlace «Abrir la página para probar»: la marca firmada y hasta cuándo vale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnlaceDePrueba {
    pub codigo: String,
    pub marca: String,
    pub vence_en: OffsetDateTime,
}

/// Los comandos que ofrece campañas a su adaptador HTTP.
pub trait ComandosCampanas: Send + Sync {
    /// Copia solo las preguntas activas de una campaña que la persona puede leer.
    fn copiar_cuestionario(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        origen: CampanaId,
        version: i32,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;

    fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosNuevaCampana,
    ) -> impl Future<Output = Result<CampanaId, ErrorDeCampanas>> + Send;
    fn editar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        d: CambioDeCampana,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
    fn guardar_landing(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        p: PedidoLanding,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
    fn subir_pagina(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        bytes: Vec<u8>,
        tipo: &'static str,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
    fn descartar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        hallazgo: Uuid,
        motivo: &str,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
    fn comprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        clave: &str,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
    fn enlace_de_prueba(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
    ) -> impl Future<Output = Result<EnlaceDePrueba, ErrorDeCampanas>> + Send;
    fn publicar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
    fn terminar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
}

/// Los puertos que usa el servicio de comandos.
pub struct PuertosComandos<G, L, E, M, P, A, F, X> {
    pub guardar: G,
    pub leer: L,
    pub empresas: E,
    pub marcas: M,
    pub productos: P,
    pub anuncios: A,
    pub archivos: F,
    pub entorno: X,
    /// La clave HMAC de la marca de prueba (de `config`).
    pub clave_prueba: Vec<u8>,
}

/// Implementa [`ComandosCampanas`] sobre sus puertos.
pub struct ServicioComandosCampanas<G, L, E, M, P, A, F, X>(pub PuertosComandos<G, L, E, M, P, A, F, X>);

/// Un dato inválido del dominio.
fn dato(campo: &'static str, motivo: impl Into<String>) -> ErrorDeCampanas {
    ErrorDeCampanas::Regla(ErrorCampanas::Dato {
        campo,
        motivo: motivo.into(),
    })
}

/// La persona del actor; un comando de campañas siempre lo hace alguien con usuario.
fn persona(actor: &Actor) -> Result<UsuarioId, ErrorDeCampanas> {
    actor.usuario.ok_or(ErrorDeCampanas::SinPermiso)
}

/// Un texto obligatorio de 1 a `max` caracteres, sin caracteres de control.
fn texto(campo: &'static str, t: &str, max: usize) -> Result<String, ErrorDeCampanas> {
    let t = t.trim();
    let n = t.chars().count();
    if n == 0 || n > max || t.chars().any(char::is_control) {
        return Err(dato(
            campo,
            format!("de 1 a {max} caracteres, sin caracteres de control"),
        ));
    }
    Ok(t.to_owned())
}

/// Arma la cobertura con los tipos de `kernel`.
fn cobertura(f: &str, c: &str) -> Result<CoberturaConsentimiento, ErrorDeCampanas> {
    let finalidad = FinalidadConsentimiento::desde_texto(f)
        .ok_or_else(|| dato("consentimiento.cubre", "finalidad desconocida"))?;
    let canal = CanalConsentimiento::desde_texto(c)
        .ok_or_else(|| dato("consentimiento.cubre", "canal desconocido"))?;
    Ok(CoberturaConsentimiento { finalidad, canal })
}

/// Arma una pregunta del dominio desde lo que llegó (las nuevas llevan un id provisional que la base reemplaza).
fn pregunta(p: &PedidoPregunta) -> Result<(Option<PreguntaId>, Pregunta), ErrorDeCampanas> {
    let tipo = TipoPregunta::desde_texto(&p.tipo)
        .ok_or_else(|| dato("preguntas.tipo", "tipo de pregunta desconocido"))?;
    if p.orden > 500 || p.paso > 20 {
        return Err(dato("preguntas.orden", "hasta 500 preguntas en 20 pasos"));
    }
    let q = Pregunta {
        id: PreguntaId::desde(p.id.unwrap_or(Uuid::nil())),
        paso: p.paso,
        orden: p.orden,
        etiqueta: p.etiqueta.trim().to_owned(),
        tipo,
        obligatoria: p.obligatoria,
        ayuda: p
            .ayuda
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned),
        palabra: p
            .palabra
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned),
        opciones: p
            .opciones
            .iter()
            .map(|(t, d, pts)| Opcion {
                texto: t.trim().to_owned(),
                descalifica: *d,
                puntos: *pts,
            })
            .collect(),
        retirada: false,
    };
    Ok((p.id.map(PreguntaId::desde), q))
}

/// Un dominio propio en minúsculas y una ruta que empieza con `/`; los dos o ninguno.
fn direccion_propia(
    d: Option<&str>,
    r: Option<&str>,
) -> Result<(Option<String>, Option<String>), ErrorDeCampanas> {
    match (
        d.map(str::trim).filter(|x| !x.is_empty()),
        r.map(str::trim).filter(|x| !x.is_empty()),
    ) {
        (None, None) => Ok((None, None)),
        (Some(d), Some(r)) => {
            let d = d.to_ascii_lowercase();
            let etiqueta_ok = |e: &str| {
                !e.is_empty()
                    && e.len() <= 63
                    && !e.starts_with('-')
                    && !e.ends_with('-')
                    && e.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            };
            if d.len() > 253 || d.split('.').count() < 2 || !d.split('.').all(etiqueta_ok) {
                return Err(dato(
                    "dominio_url",
                    "un dominio como renaser.pe, sin https:// ni ruta",
                ));
            }
            let ruta_ok = r.starts_with('/')
                && r.len() <= 201
                && r.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/_-".contains(&b))
                && !r.contains("//");
            if !ruta_ok {
                return Err(dato(
                    "ruta_url",
                    "una ruta como /taller, de letras, dígitos, - o _",
                ));
            }
            Ok((Some(d), Some(r.to_owned())))
        }
        _ => Err(dato("dominio_url", "el dominio propio va con su ruta")),
    }
}

impl<G, L, E, M, P, A, F, X> ServicioComandosCampanas<G, L, E, M, P, A, F, X>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    P: LeerProductos,
    A: LeerAnuncios,
    F: ArchivosDePagina,
    X: Entorno,
{
    /// Decide el permiso y carga la campaña, que tiene que ser de una marca que el actor ve. Devuelve también su marca.
    async fn cargar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        permiso: Permiso,
        uso: Uso,
    ) -> Result<(VistaCampana, MarcaId), ErrorDeCampanas> {
        let s = &self.0;
        let visibles = decidir(&s.empresas, &s.marcas, actor, empresa, permiso, uso).await?;
        let campana = s
            .leer
            .campana(empresa, c)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)?;
        let marca = marca_visible(&s.productos, &visibles, empresa, campana.producto).await?;
        Ok((campana, marca))
    }

    /// La campaña con su landing (que tiene que existir).
    async fn con_landing(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        uso: Uso,
    ) -> Result<(VistaCampana, VistaLanding, bool), ErrorDeCampanas> {
        let (campana, _) = self
            .cargar(actor, empresa, c, Permiso::CampanasManejar, uso)
            .await?;
        let mut landing = self
            .0
            .leer
            .landing(empresa, c)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)?;
        crate::systeme::cargar_agenda(&self.0.productos, empresa, &campana, &mut landing).await?;
        let pixel_de_cuenta = self
            .cuenta(empresa, campana.cuenta)
            .await?
            .is_some_and(|c| c.pixel.is_some());
        Ok((campana, landing, pixel_de_cuenta))
    }

    /// La cuenta que anuncia, si se nombra.
    async fn cuenta(
        &self,
        empresa: EmpresaId,
        cuenta: Option<Uuid>,
    ) -> Result<Option<crate::ports::CuentaDeCampana>, ErrorDeCampanas> {
        match cuenta {
            None => Ok(None),
            Some(id) => Ok(self.0.anuncios.cuenta(empresa, id).await?),
        }
    }

    /// Valida los datos de una campaña: producto visible, cuenta de la empresa y datos del dominio.
    async fn validar_datos(
        &self,
        visibles: &kernel::MarcasVisibles,
        empresa: EmpresaId,
        d: &DatosNuevaCampana,
    ) -> Result<DatosCampana, ErrorDeCampanas> {
        marca_visible(&self.0.productos, visibles, empresa, d.producto).await?;
        if d.cuenta.is_some() && self.cuenta(empresa, d.cuenta).await?.is_none() {
            return Err(dato("cuenta_anuncios_id", "la cuenta no es de la empresa"));
        }
        Ok(DatosCampana::nuevos(
            &d.nombre,
            d.frase.as_deref(),
            d.inicia_en,
            d.termina_en,
            d.plantilla_confirmacion.as_deref(),
            d.id_externo.as_deref(),
        )?)
    }

    /// Valida lo que llega para la landing y lo convierte en tipos del dominio.
    async fn landing_valida(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        p: &PedidoLanding,
    ) -> Result<(DatosLanding, Vec<(Option<PreguntaId>, Pregunta)>), ErrorDeCampanas> {
        let registro = Registro::desde_texto(&p.registro)
            .ok_or_else(|| dato("registro", "formulario o cuestionario"))?;
        let preguntas = p.preguntas.iter().map(pregunta).collect::<Result<Vec<_>, _>>()?;
        let definiciones: Vec<Pregunta> = preguntas.iter().map(|(_, q)| q.clone()).collect();
        validar_cuestionario(registro, &definiciones)?;
        let etapas: Vec<Etapa> = p
            .etapas
            .iter()
            .map(|(n, d)| Etapa {
                nombre: n.clone(),
                disparador: d.clone(),
            })
            .collect();
        match &p.prefijo_eventos {
            Some(prefijo) => validar_etapas(prefijo, &etapas)?,
            None if !etapas.is_empty() => {
                return Err(dato("prefijo_eventos", "las etapas necesitan el prefijo"));
            }
            None => {}
        }
        let consentimiento = match &p.consentimiento {
            None => None,
            Some(k) => {
                let cubre = k
                    .cubre
                    .iter()
                    .map(|(f, c)| cobertura(f, c))
                    .collect::<Result<Vec<_>, _>>()?;
                Some(ConsentimientoDeLanding::nuevo(&k.version, &k.texto, cubre)?)
            }
        };
        if let Some(px) = p.pixel_recurso_id {
            let ok = self
                .0
                .anuncios
                .pixel(empresa, px)
                .await?
                .is_some_and(|x| x.marca.is_none_or(|m| m == marca));
            if !ok {
                return Err(dato(
                    "pixel_recurso_id",
                    "el Pixel no es un Pixel de Meta de la empresa y de la marca",
                ));
            }
        }
        let link_pago = match p.link_pago.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
            None => None,
            Some(l)
                if l.starts_with("https://") && l.len() <= 2_000 && !l.chars().any(char::is_whitespace) =>
            {
                Some(l.to_owned())
            }
            Some(_) => return Err(dato("link_pago", "un enlace https:// de hasta 2 000 caracteres")),
        };
        let (dominio_url, ruta_url) = direccion_propia(p.dominio_url.as_deref(), p.ruta_url.as_deref())?;
        let direccion = match p.direccion.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
            None => None,
            Some(d) => Some(texto("direccion", d, 2_000)?),
        };
        let landing = DatosLanding {
            titular: texto("titular", &p.titular, 200)?,
            descripcion: texto("descripcion", &p.descripcion, 2_000)?,
            registro,
            link_pago,
            dominio_url,
            ruta_url,
            direccion,
            prefijo_eventos: p.prefijo_eventos.clone(),
            etapas,
            filtro: p.filtro,
            puntaje_minimo: p.puntaje_minimo,
            consentimiento,
            pixel: p.pixel_recurso_id,
        };
        Ok((landing, preguntas))
    }
}

impl<G, L, E, M, P, A, F, X> ComandosCampanas for ServicioComandosCampanas<G, L, E, M, P, A, F, X>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    P: LeerProductos,
    A: LeerAnuncios,
    F: crate::systeme::AnalizarSubidas,
    X: Entorno,
{
    /// Mantiene el consentimiento y delega al guardado normal el retiro de las preguntas antiguas.
    async fn copiar_cuestionario(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        origen: CampanaId,
        version: i32,
    ) -> Result<(), ErrorDeCampanas> {
        let (campana, mut destino, _) = self.con_landing(actor, empresa, c, Uso::Cambio).await?;
        if campana.version != version || campana.estado == EstadoCampana::Terminada {
            return Err(ErrorDeCampanas::Version);
        }
        if c == origen {
            return Err(dato("origen_id", "Elige otra campaña."));
        }
        self.cargar(actor, empresa, origen, Permiso::CampanasVer, Uso::Consulta)
            .await?;
        let fuente = self
            .0
            .leer
            .landing(empresa, origen)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)?;
        let preguntas = fuente
            .preguntas
            .into_iter()
            .filter(|q| !q.retirada)
            .collect::<Vec<_>>();
        validar_cuestionario(fuente.datos.registro, &preguntas)?;
        destino.datos.registro = fuente.datos.registro;
        destino.datos.filtro = fuente.datos.filtro;
        destino.datos.puntaje_minimo = fuente.datos.puntaje_minimo;
        let nuevas = preguntas
            .into_iter()
            .map(|mut p| {
                p.id = PreguntaId::desde(Uuid::nil());
                (None, p)
            })
            .collect::<Vec<_>>();
        self.0
            .guardar
            .guardar_landing(
                &Autor::equipo(actor),
                empresa,
                c,
                version,
                &destino.datos,
                &nuevas,
            )
            .await?;
        Ok(())
    }

    /// Crea la campaña en borrador con un código público nuevo (`campanas:manejar`).
    async fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: DatosNuevaCampana,
    ) -> Result<CampanaId, ErrorDeCampanas> {
        let s = &self.0;
        let visibles = decidir(
            &s.empresas,
            &s.marcas,
            actor,
            empresa,
            Permiso::CampanasManejar,
            Uso::Cambio,
        )
        .await?;
        let quien = persona(actor)?;
        let datos = self.validar_datos(&visibles, empresa, &d).await?;
        for _ in 0..INTENTOS_DE_CODIGO {
            let nueva = NuevaCampana {
                codigo: CodigoPublico::desde_azar(s.entorno.azar_de_codigo())
                    .como_texto()
                    .to_owned(),
                producto: d.producto,
                fecha_evento: d.fecha_evento,
                cuenta: d.cuenta,
                datos: datos.clone(),
            };
            match s
                .guardar
                .crear(&Autor::equipo(actor), empresa, quien, &nueva)
                .await
            {
                Err(ErrorGuardar::CodigoRepetido) => continue,
                Err(ErrorGuardar::NoExiste(campo)) => return Err(dato(campo, "no es de la empresa")),
                otro => return Ok(otro?),
            }
        }
        Err(ErrorGuardar::CodigoRepetido.into())
    }

    /// Edita los datos (solo en borrador y con la versión al día).
    async fn editar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        d: CambioDeCampana,
    ) -> Result<(), ErrorDeCampanas> {
        let s = &self.0;
        let visibles = decidir(
            &s.empresas,
            &s.marcas,
            actor,
            empresa,
            Permiso::CampanasManejar,
            Uso::Cambio,
        )
        .await?;
        let actual = s
            .leer
            .campana(empresa, c)
            .await?
            .ok_or(ErrorDeCampanas::NoExiste)?;
        marca_visible(&s.productos, &visibles, empresa, actual.producto).await?;
        let datos = self.validar_datos(&visibles, empresa, &d.datos).await?;
        let autor = Autor::equipo(actor);
        let cambio = CambioGuardado {
            version: d.version,
            producto: d.datos.producto,
            fecha_evento: d.datos.fecha_evento,
            cuenta: d.datos.cuenta,
            datos,
        };
        let r = s.guardar.editar(&autor, empresa, c, &cambio).await;
        match r {
            Err(ErrorGuardar::NoExiste(campo)) if campo != "campana" => {
                Err(dato(campo, "no es de la empresa"))
            }
            otro => Ok(otro?),
        }
    }

    /// Guarda la landing y su cuestionario con la regla de editar preguntas (plan §4.8).
    async fn guardar_landing(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        p: PedidoLanding,
    ) -> Result<(), ErrorDeCampanas> {
        let (_, marca) = self
            .cargar(actor, empresa, c, Permiso::CampanasManejar, Uso::Cambio)
            .await?;
        let (landing, preguntas) = self.landing_valida(empresa, marca, &p).await?;
        Ok(self
            .0
            .guardar
            .guardar_landing(&Autor::equipo(actor), empresa, c, p.version, &landing, &preguntas)
            .await?)
    }

    /// Sube una página HTML o ZIP con sus topes y la deja como vigente; los mismos bytes no cambian nada.
    async fn subir_pagina(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        bytes: Vec<u8>,
        tipo: &'static str,
    ) -> Result<(), ErrorDeCampanas> {
        let (_, _, _) = self.con_landing(actor, empresa, c, Uso::Cambio).await?;
        let bytes = self.0.archivos.validar_subida(bytes, tipo).await?;
        let archivo = self
            .0
            .archivos
            .guardar_pagina(empresa, bytes, tipo, actor.usuario)
            .await?;
        self.0
            .guardar
            .subir_pagina(&Autor::equipo(actor), empresa, c, archivo)
            .await?;
        Ok(())
    }

    /// La decisión se asocia a la página y la ronda observadas por el actor autorizado.
    async fn descartar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        id: Uuid,
        motivo: &str,
    ) -> Result<(), ErrorDeCampanas> {
        let (campana, l, _) = self.con_landing(actor, empresa, c, Uso::Cambio).await?;
        let motivo = texto("motivo", motivo, 500)?;
        let usuario = persona(actor)?;
        let archivo = l.archivo.ok_or(ErrorDeCampanas::NoExiste)?;
        let ronda = l.revisada_en.ok_or(ErrorDeCampanas::NoExiste)?;
        if l.revision_huella.as_ref() != Some(&huella_actual(&campana, &l)) {
            return Err(ErrorDeCampanas::Version);
        }
        let hallazgos = self.0.leer.hallazgos(empresa, c, archivo, ronda).await?;
        let h = hallazgos
            .iter()
            .find(|h| h["id"] == id.to_string())
            .ok_or(ErrorDeCampanas::NoExiste)?;
        if h["tipo"] == "formulario" || h["estado"] != "abierto" {
            return Err(ErrorDeCampanas::Aprobacion(
                "El hallazgo no se puede descartar.".into(),
            ));
        }
        self.0
            .guardar
            .descartar(
                &Autor::equipo(actor),
                empresa,
                c,
                crate::systeme::Descarte {
                    id,
                    usuario,
                    archivo,
                    ronda,
                    motivo,
                    version: campana.version,
                },
            )
            .await?;
        Ok(())
    }

    /// Marca «Se abrió» (el CRM comprueba que sirve la página aprobada en su link) o «Ya lo vi en Meta».
    async fn comprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        clave: &str,
    ) -> Result<(), ErrorDeCampanas> {
        let (campana, landing, pixel) = self.con_landing(actor, empresa, c, Uso::Cambio).await?;
        if pasos_de(&campana, &landing, pixel).pasos.actual < 6 {
            return Err(
                ErrorCampanas::PasoFueraDeOrden(pasos_de(&campana, &landing, pixel).pasos.actual).into(),
            );
        }
        let cual = match clave {
            "abrio" => {
                if landing.datos.dominio_url.is_some() {
                    return Err(ErrorDeCampanas::NoSePuedeComprobar(
                        "Con un dominio propio, la visita tiene que llegar desde ese dominio.",
                    ));
                }
                // Lo anota la portada pública al abrirse con el enlace de prueba (issue #99); el botón solo lo confirma.
                if !landing.abierta_tras_aprobar() {
                    return Err(ErrorDeCampanas::NoSePuedeComprobar(
                        "Abre la página con «Abrir la página para probar»: el CRM anota la visita solo.",
                    ));
                }
                return Ok(());
            }
            "meta" => Comprobacion::Meta(persona(actor)?),
            _ => return Err(ErrorDeCampanas::NoExiste),
        };
        let ahora = self.0.entorno.ahora();
        Ok(self
            .0
            .guardar
            .comprobar(&Autor::equipo(actor), empresa, c, &cual, ahora)
            .await?)
    }

    /// Firma la marca de prueba de 24 horas para abrir la página aprobada y registrarse sin que cuente (R10).
    async fn enlace_de_prueba(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
    ) -> Result<EnlaceDePrueba, ErrorDeCampanas> {
        let (campana, landing, pixel) = self.con_landing(actor, empresa, c, Uso::EnlaceDePrueba).await?;
        if pasos_de(&campana, &landing, pixel).pasos.actual < 6 {
            return Err(ErrorCampanas::PasoFueraDeOrden(5).into());
        }
        let vence_en = self.0.entorno.ahora() + time::Duration::seconds(VIDA_SEGUNDOS);
        let marca = firmar_marca(
            &self.0.clave_prueba,
            empresa,
            c,
            persona(actor)?,
            vence_en.unix_timestamp(),
        )
        .ok_or_else(|| kernel::ErrorAlmacen::Interno("no se pudo firmar la marca de prueba".into()))?;
        Ok(EnlaceDePrueba {
            codigo: campana.codigo,
            marca,
            vence_en,
        })
    }

    /// Publica (`campanas:publicar`): bajo el candado, con lo que falta para publicar de la landing y la cuenta.
    async fn publicar(&self, actor: &Actor, empresa: EmpresaId, c: CampanaId) -> Result<(), ErrorDeCampanas> {
        let (campana, _) = self
            .cargar(actor, empresa, c, Permiso::CampanasPublicar, Uso::Cambio)
            .await?;
        let conectada = self
            .cuenta(empresa, campana.cuenta)
            .await?
            .is_some_and(|c| c.conectada);
        let autor = Autor::equipo(actor);
        Ok(self
            .0
            .guardar
            .cambiar_estado(&autor, empresa, c, EstadoCampana::Publicada, conectada)
            .await?)
    }

    /// Termina una campaña publicada: cierra el registro.
    async fn terminar(&self, actor: &Actor, empresa: EmpresaId, c: CampanaId) -> Result<(), ErrorDeCampanas> {
        self.cargar(actor, empresa, c, Permiso::CampanasPublicar, Uso::Cambio)
            .await?;
        let autor = Autor::equipo(actor);
        Ok(self
            .0
            .guardar
            .cambiar_estado(&autor, empresa, c, EstadoCampana::Terminada, true)
            .await?)
    }
}

#[path = "generacion.rs"]
mod generacion;

#[path = "disenos.rs"]
pub(super) mod disenos;

/// La revisión y la aprobación tienen acceso al material del generador sin crear una dependencia circular.
pub trait ControlDeLanding: Send + Sync {
    fn revisar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
    fn completar_paso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        paso: &str,
        mapa: crate::systeme::Mapeo,
    ) -> impl Future<Output = Result<(), ErrorDeCampanas>> + Send;
}

impl<G, L, E, M, P, A, F, X, R> ControlDeLanding
    for crate::disenos::ComandosDisenos<ServicioComandosCampanas<G, L, E, M, P, A, F, X>, R>
where
    R: crate::disenos::MaterialDiseno,
    G: GuardarCampanas + crate::disenos::GuardarDisenos,
    L: LeerCampanas,
    E: ConsultaEmpresa,
    M: LeerMarcasVisibles,
    P: LeerProductos,
    A: LeerAnuncios,
    F: crate::systeme::AnalizarSubidas,
    X: Entorno,
{
    /// La revisión valida el material de los kits guardados o inspecciona la subida con el formulario y agenda vigentes.
    async fn revisar(&self, actor: &Actor, empresa: EmpresaId, c: CampanaId) -> Result<(), ErrorDeCampanas> {
        let (campana, landing, _) = self.campanas.con_landing(actor, empresa, c, Uso::Cambio).await?;
        if landing
            .huella_guardada
            .as_ref()
            .is_some_and(|h| h != &disenos::compatibilidad(&campana, &landing))
        {
            return Err(ErrorDeCampanas::Version);
        }
        if landing.huella_guardada.is_some() {
            disenos::verificar(
                (&self.campanas.0.guardar, &self.material),
                actor,
                empresa,
                &campana,
                &landing,
                None,
                false,
            )
            .await?;
        }
        let subida = if landing.origen.as_deref() == Some("subida") {
            let vista =
                crate::systeme::inspeccionar(&self.campanas.0.archivos, empresa, &landing, true).await?;
            let hallazgos = vista.revisar(&campana, &landing);
            if self
                .campanas
                .0
                .productos
                .agenda(empresa, campana.producto)
                .await?
                != landing.agenda
            {
                return Err(ErrorDeCampanas::Version);
            }
            Some(crate::systeme::Ronda {
                version: campana.version,
                anterior: landing.revisada_en,
                hallazgos,
            })
        } else {
            None
        };
        let estado = if subida.as_ref().is_some_and(|s| !s.hallazgos.is_empty()) {
            "con_hallazgos"
        } else {
            "sin_hallazgos"
        };
        let revision = crate::ports::RevisionDePagina {
            version_generada: (landing.origen.as_deref() == Some("generador")).then_some(campana.version),
            trabajo: None,
            huella_generacion: None,
            archivo: landing.archivo.ok_or(ErrorCampanas::PasoFueraDeOrden(1))?,
            huella: huella_actual(&campana, &landing),
            estado,
            subida,
            ahora: self.campanas.0.entorno.ahora(),
        };
        Ok(self
            .campanas
            .0
            .guardar
            .revisar(&Autor::equipo(actor), empresa, c, &revision)
            .await?)
    }

    /// Completa el paso 4 o el 5 si es el que toca (409 `paso_fuera_de_orden` si no).
    async fn completar_paso(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        c: CampanaId,
        paso: &str,
        mapa: crate::systeme::Mapeo,
    ) -> Result<(), ErrorDeCampanas> {
        let clave = Clave::desde_texto(paso).ok_or(ErrorDeCampanas::NoExiste)?;
        let (campana, landing, pixel) = self.campanas.con_landing(actor, empresa, c, Uso::Cambio).await?;
        let montaje = if clave == Clave::Aprobar && landing.origen.as_deref() == Some("subida") {
            Some(
                crate::systeme::preparar(
                    &self.campanas.0.archivos,
                    &self.campanas.0.productos,
                    empresa,
                    &campana,
                    &landing,
                    &mapa,
                )
                .await?,
            )
        } else {
            if !mapa.is_empty() {
                return Err(ErrorDeCampanas::Aprobacion(
                    "La edición no admite un selector de la subida.".into(),
                ));
            }
            None
        };
        pasos_de(&campana, &landing, pixel).pasos.puede_completar(clave)?;
        let quien = persona(actor)?;
        if clave == Clave::Aprobar && landing.huella_guardada.is_some() {
            disenos::verificar(
                (&self.campanas.0.guardar, &self.material),
                actor,
                empresa,
                &campana,
                &landing,
                None,
                false,
            )
            .await?;
        }
        let ahora = self.campanas.0.entorno.ahora();
        let archivo = (clave == Clave::Aprobar).then_some(landing.archivo).flatten();
        let paso = PasoCompletado {
            montaje,
            version_generada: (landing.origen.as_deref() == Some("generador")).then_some(campana.version),
            quien,
            paso: clave,
            archivo,
            ahora,
        };
        Ok(self
            .campanas
            .0
            .guardar
            .completar_paso(&Autor::equipo(actor), empresa, c, &paso)
            .await?)
    }
}
