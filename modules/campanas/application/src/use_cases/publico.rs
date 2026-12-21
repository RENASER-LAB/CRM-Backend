//! Lo público de campañas, sin sesión: servir la página aprobada de `/l/{codigo}/` y lo que pide el receptor único de registro
//! ([`RegistroEnCampanas`]): ubicar por código (política de lectura, plan §4.8), evaluar el envío con el cuestionario (el
//! servidor valida y califica, R25), validar la marca de prueba y anotar la prueba recibida. Todo lo que no existe da `None`,
//! así quien llama responde el mismo 404.

use crate::ports::{
    ArchivosDePagina, Comprobacion, ConsultaEmpresa, Entorno, EstadoEmpresa, GuardarCampanas, LeerAnuncios,
    LeerCampanas, LeerProductos, VistaLanding,
};
use campanas_api::{
    ConsentimientoPublico, DatosDeRegistro, EnvioDeRespuestas, ErrorEvaluacion, Evaluacion,
    RegistroEnCampanas,
};
use campanas_domain::{
    AmbitoDePrueba, CodigoPublico, EstadoCampana, Pregunta, Registro, TipoPregunta, calificar,
    nombre_de_etapa, telefono_e164, validar_respuesta, verificar_marca,
};
use kernel::{Autor, CampanaId, EmpresaId, ErrorAlmacen, PreguntaId};
use std::collections::{BTreeMap, HashSet};

/// Una página lista para servir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginaPublica {
    pub subida: bool,
    pub bytes: Vec<u8>,
    pub tipo: String,
    pub prueba: bool,
    pub temporal: Option<(String, i64)>,
}

/// Solo los datos que la propia landing necesita para identificar el Pixel y sus etapas.
pub struct MedicionPublica {
    pub pixel: String,
    pub prefijo: String,
    pub etapas: Vec<EtapaPublica>,
    pub prueba: bool,
}

/// El nombre que verá Meta y el disparador que escucha la página.
pub struct EtapaPublica {
    pub evento: String,
    pub nombre: String,
    pub disparador: String,
}

/// Implementa lo público de campañas.
pub struct ServicioPublico<G, L, P, F, X, E, A> {
    pub empresas: E,
    pub anuncios: A,
    pub guardar: G,
    pub leer: L,
    pub productos: P,
    pub archivos: F,
    pub entorno: X,
    pub clave_prueba: Vec<u8>,
}

fn invalido(motivo: impl Into<String>) -> ErrorEvaluacion {
    ErrorEvaluacion::DatoInvalido {
        campo: "respuestas",
        motivo: motivo.into(),
    }
}

/// El primer valor no vacío de la respuesta a la primera pregunta de ese tipo.
fn valor_de(
    preguntas: &[&Pregunta],
    respuestas: &BTreeMap<PreguntaId, Vec<String>>,
    tipo: TipoPregunta,
) -> Option<String> {
    preguntas.iter().filter(|q| q.tipo == tipo).find_map(|q| {
        respuestas
            .get(&q.id)?
            .iter()
            .map(|v| v.trim())
            .find(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

/// Valida y califica un envío contra las preguntas de la landing (activas y retiradas). Ver [`RegistroEnCampanas::evaluar`].
pub(crate) fn evaluar_envio(
    landing: &VistaLanding,
    envio: &EnvioDeRespuestas,
    anterior: Option<(bool, Option<i16>)>,
) -> Result<Evaluacion, ErrorEvaluacion> {
    let mut respuestas: BTreeMap<PreguntaId, Vec<String>> = BTreeMap::new();
    for (id, valores) in &envio.respuestas {
        let id = PreguntaId::desde(*id);
        if !landing.preguntas.iter().any(|q| q.id == id) {
            return Err(invalido("una respuesta no es de una pregunta de esta landing"));
        }
        if respuestas.insert(id, valores.clone()).is_some() {
            return Err(invalido("una pregunta viene dos veces"));
        }
    }
    let respondidas: HashSet<PreguntaId> = respuestas.keys().copied().collect();
    let de_la_anterior = landing
        .preguntas
        .iter()
        .any(|q| q.retirada && respondidas.contains(&q.id));
    // Las que se miran: las respondidas y, si no viene de la página anterior, las activas que tocan (todas en un completo, las del
    // paso enviado en un parcial).
    let miradas: Vec<&Pregunta> = landing
        .preguntas
        .iter()
        .filter(|q| {
            respondidas.contains(&q.id)
                || (!de_la_anterior && !q.retirada && (envio.completo || q.paso == envio.paso))
        })
        .collect();
    let vacia = Vec::new();
    for q in &miradas {
        validar_respuesta(q, respuestas.get(&q.id).unwrap_or(&vacia)).map_err(invalido)?;
    }
    let nombre =
        valor_de(&miradas, &respuestas, TipoPregunta::Nombre).ok_or_else(|| invalido("falta el nombre"))?;
    let telefono = valor_de(&miradas, &respuestas, TipoPregunta::Whatsapp)
        .ok_or_else(|| invalido("falta el WhatsApp"))?;
    let correo = valor_de(&miradas, &respuestas, TipoPregunta::Email);
    let regla = if de_la_anterior {
        anterior
    } else {
        Some((
            landing.datos.registro == Registro::Cuestionario && landing.datos.filtro,
            landing.datos.puntaje_minimo,
        ))
    };
    // Un envío completo sin regla comprobable queda pendiente de revisión en seguimiento.
    let (calificado, puntaje) = if let (true, Some((con_filtro, minimo))) = (envio.completo, regla) {
        let todas: Vec<Pregunta> = miradas.iter().map(|q| (*q).clone()).collect();
        let c = calificar(&todas, &respuestas, con_filtro, minimo.map(i32::from));
        (Some(c.calificado), Some(c.puntaje))
    } else {
        (None, None)
    };
    Ok(Evaluacion {
        fecha_elegida: None,
        nombre,
        telefono: telefono_e164(&telefono),
        correo,
        respuestas: respuestas
            .into_iter()
            .filter(|(_, v)| v.iter().any(|x| !x.trim().is_empty()))
            .collect(),
        calificado,
        puntaje,
    })
}

/// Servir la página pública (lo usa el adaptador HTTP de `/l/…`).
pub trait PaginasPublicas: Send + Sync {
    /// Sin campaña vigente o sin Pixel, el guion queda inactivo.
    fn medicion(
        &self,
        codigo: &str,
        prueba: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Option<MedicionPublica>, ErrorAlmacen>> + Send;

    /// La página aprobada del código; `None` = el mismo 404 para todo.
    fn pagina(
        &self,
        ruta: &str,
        codigo: &str,
        prueba: Option<&str>,
        host: Option<&str>,
        permiso: Option<&str>,
    ) -> impl std::future::Future<Output = Result<Option<PaginaPublica>, ErrorAlmacen>> + Send;
}

impl<G, L, P: LeerProductos, F, X, E, A: LeerAnuncios> ServicioPublico<G, L, P, F, X, E, A> {
    /// El navegador y la cola miden con el mismo Pixel, siempre de la empresa y visible para el producto.
    async fn pixel_autorizado(
        &self,
        empresa: EmpresaId,
        campana: &crate::ports::VistaCampana,
        seleccion: Option<uuid::Uuid>,
    ) -> Result<Option<(uuid::Uuid, String)>, ErrorAlmacen> {
        let recurso = match (seleccion, campana.cuenta) {
            (Some(pixel), _) => Some(pixel),
            (_, Some(cuenta)) => self.anuncios.cuenta(empresa, cuenta).await?.and_then(|c| c.pixel),
            _ => None,
        };
        let Some(recurso) = recurso else { return Ok(None) };
        let Some(pixel) = self.anuncios.pixel(empresa, recurso).await? else {
            return Ok(None);
        };
        if let Some(marca) = pixel.marca {
            let productos = self.productos.marcas_de(empresa, &[campana.producto]).await?;
            if !productos.contains(&(campana.producto, marca)) {
                return Ok(None);
            }
        }
        Ok(Some((recurso, pixel.id_meta)))
    }
}

impl<G, L, P, F, X, E, A> campanas_api::LeerDestinoConversion for ServicioPublico<G, L, P, F, X, E, A>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    P: LeerProductos,
    F: ArchivosDePagina,
    X: Entorno,
    E: ConsultaEmpresa,
    A: LeerAnuncios,
{
    /// Revalida la empresa al tomar cada fila y aplica las mismas reglas de marca que medicion.
    async fn destino_conversion(
        &self,
        empresa: EmpresaId,
        id: CampanaId,
    ) -> Result<Option<campanas_api::DestinoConversion>, ErrorAlmacen> {
        if self.empresas.estado(empresa).await? != Some(EstadoEmpresa::Activa) {
            return Ok(None);
        }
        let Some(campana) = self.leer.campana(empresa, id).await? else {
            return Ok(None);
        };
        let Some(cuenta) = campana.cuenta else {
            return Ok(None);
        };
        let Some(landing) = self.leer.landing(empresa, id).await? else {
            return Ok(None);
        };
        if landing.datos.consentimiento.is_none() {
            return Ok(None);
        }
        Ok(self
            .pixel_autorizado(empresa, &campana, landing.datos.pixel)
            .await?
            .map(|(pixel, _)| campanas_api::DestinoConversion { cuenta, pixel }))
    }
}

impl<G: GuardarCampanas, L, P, F, X: Entorno, E, A> ServicioPublico<G, L, P, F, X, E, A> {
    /// La portada aprobada se sirvió con la marca de prueba: el paso «Se abrió» queda comprobado (issue #99). Solo la primera
    /// vez tras aprobar, así una recarga no llena la auditoría. La llama `pagina`.
    async fn anotar_apertura(&self, empresa: EmpresaId, campana: CampanaId) -> Result<(), ErrorAlmacen> {
        let ahora = self.entorno.ahora();
        self.guardar
            .comprobar(&Autor::sistema(), empresa, campana, &Comprobacion::Abrio, ahora)
            .await
            .map_err(|e| match e {
                crate::ports::ErrorGuardar::Almacen(e) => e,
                _ => ErrorAlmacen::Interno("No se pudo registrar la apertura de la página.".into()),
            })
    }
}

impl<G, L, P, F, X, E, A> PaginasPublicas for ServicioPublico<G, L, P, F, X, E, A>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    P: LeerProductos,
    F: crate::systeme::AnalizarSubidas,
    X: Entorno,
    E: ConsultaEmpresa,
    A: LeerAnuncios,
{
    /// Resuelve el Pixel vigente de la landing o, en su defecto, el de la cuenta de la campaña.
    async fn medicion(
        &self,
        codigo: &str,
        prueba: Option<&str>,
    ) -> Result<Option<MedicionPublica>, ErrorAlmacen> {
        let ubicacion = match prueba {
            Some(marca) => self.validar_prueba(marca, codigo).await?.map(|(e, c, _)| (e, c)),
            None => self.ubicar_publica(codigo).await?,
        };
        let Some((empresa, id)) = ubicacion else {
            return Ok(None);
        };
        let Some(landing) = self.leer.landing(empresa, id).await? else {
            return Ok(None);
        };
        if landing.archivo_aprobado.is_none() || landing.datos.etapas.is_empty() {
            return Ok(None);
        }
        let Some(prefijo) = landing.datos.prefijo_eventos else {
            return Ok(None);
        };
        let Some(campana) = self.leer.campana(empresa, id).await? else {
            return Ok(None);
        };
        let Some((_, pixel)) = self
            .pixel_autorizado(empresa, &campana, landing.datos.pixel)
            .await?
        else {
            return Ok(None);
        };
        let etapas = landing
            .datos
            .etapas
            .into_iter()
            .map(|e| EtapaPublica {
                evento: nombre_de_etapa(&prefijo, &e.nombre),
                nombre: e.nombre,
                disparador: e.disparador,
            })
            .collect();
        Ok(Some(MedicionPublica {
            pixel,
            prefijo,
            etapas,
            prueba: prueba.is_some(),
        }))
    }

    /// La página aprobada de `/l/{codigo}/`: la de una campaña publicada o, con una marca de prueba válida de esa campaña, la
    /// de una en borrador (así se prueba antes de publicar). `None` en todo otro caso (el mismo 404).
    async fn pagina(
        &self,
        ruta: &str,
        codigo: &str,
        prueba: Option<&str>,
        host: Option<&str>,
        permiso: Option<&str>,
    ) -> Result<Option<PaginaPublica>, ErrorAlmacen> {
        let ahora = self.entorno.ahora().unix_timestamp();
        let base = format!("/l/{codigo}/");
        let nativo = campanas_domain::sitio::activo(ruta).is_some();
        let recurso = nativo || campanas_domain::sitio::pasivo(ruta).is_some();
        let mut esperado = None;
        let mut por_marca = false;
        let (empresa, campana, ensayo) = if let Some((e, c)) = self.ubicar_publica(codigo).await? {
            (e, c, false)
        } else if let Some(marca) = prueba {
            let Some((e, c, _)) = self.validar_prueba(marca, codigo).await? else {
                return Ok(None);
            };
            por_marca = true;
            (e, c, true)
        } else if let (true, Some(p), Some(h)) = (recurso, permiso, host) {
            let Some(a) = AmbitoDePrueba::de_codigo(&self.clave_prueba, p, h, &base, ahora) else {
                return Ok(None);
            };
            if self.empresas.estado(a.empresa).await? != Some(EstadoEmpresa::Activa)
                || !self
                    .leer
                    .campana(a.empresa, a.campana)
                    .await?
                    .is_some_and(|c| c.codigo == codigo && c.estado != EstadoCampana::Terminada)
            {
                return Ok(None);
            }
            esperado = Some(a.archivo);
            (a.empresa, a.campana, true)
        } else {
            return Ok(None);
        };
        let Some(landing) = self.leer.landing(empresa, campana).await? else {
            return Ok(None);
        };
        let Some(aprobada) = landing
            .archivo_aprobado
            .filter(|a| esperado.is_none_or(|e| *a == e))
        else {
            return Ok(None);
        };
        if esperado.is_some() && landing.montaje.is_none() && !nativo {
            return Ok(None);
        }
        let temporal = match (host, prueba) {
            (Some(dominio), Some(marca)) if ensayo && !recurso => {
                let ambito = AmbitoDePrueba {
                    empresa,
                    campana,
                    archivo: aprobada,
                    dominio,
                    ruta: &base,
                };
                ambito.por_codigo(&self.clave_prueba, marca, ahora)
            }
            _ => None,
        };
        let Some((bytes, tipo)) = self.archivos.leer(empresa, aprobada).await? else {
            return Ok(None);
        };
        let subida = landing.montaje.is_some();
        // Con dominio propio, la visita tiene que llegar desde ese dominio (`sitio.rs`), no desde el enlace del CRM.
        let abrir = por_marca
            && ruta == "index.html"
            && landing.datos.dominio_url.is_none()
            && landing.pagina_aprobada()
            && !landing.abierta_tras_aprobar();
        let recurso = if let Some(m) = landing.montaje {
            if ruta == "fragmento" {
                return Ok(None);
            }
            self.archivos
                .montar(bytes, tipo, m, ruta.to_owned(), false)
                .await
                .map_err(|_| ErrorAlmacen::NoDisponible)?
        } else {
            self.archivos.recurso(bytes, tipo, ruta)
        };
        if abrir && recurso.is_some() {
            self.anotar_apertura(empresa, campana).await?;
        }
        Ok(recurso.map(|(bytes, tipo)| PaginaPublica {
            subida,
            bytes,
            tipo,
            prueba: ensayo || prueba.is_some(),
            temporal,
        }))
    }
}

impl<G, L, P, F, X, E, A> RegistroEnCampanas for ServicioPublico<G, L, P, F, X, E, A>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    P: LeerProductos,
    F: ArchivosDePagina,
    X: Entorno,
    E: ConsultaEmpresa,
    A: LeerAnuncios,
{
    /// El código debe ubicar una campaña publicada de una empresa activa, tanto al servir como al registrar.
    async fn ubicar_publica(&self, codigo: &str) -> Result<Option<(EmpresaId, CampanaId)>, ErrorAlmacen> {
        if CodigoPublico::leer(codigo).is_err() {
            return Ok(None);
        }
        let Some((empresa, campana)) = self.leer.ubicar_publica(codigo).await? else {
            return Ok(None);
        };
        Ok(
            (self.empresas.estado(empresa).await? == Some(EstadoEmpresa::Activa))
                .then_some((empresa, campana)),
        )
    }

    /// La marca sale del producto de la campaña (ventas), nunca del cuerpo.
    async fn para_registro(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Option<DatosDeRegistro>, ErrorAlmacen> {
        let Some(c) = self.leer.registro(empresa, campana).await? else {
            return Ok(None);
        };
        let Some(marca) = self
            .productos
            .marcas_de(empresa, &[c.producto])
            .await?
            .into_iter()
            .find(|(p, _)| *p == c.producto)
            .map(|(_, m)| m)
        else {
            return Ok(None);
        };
        // Usa la marca ya resuelta por ventas y fija el destino antes de encolar la conversión.
        let pixel = match c.cuenta {
            Some(cuenta) => self
                .anuncios
                .pixel_de_registro(empresa, cuenta, c.pixel)
                .await?
                .filter(|(_, m)| m.is_none_or(|id| id == marca))
                .map(|(recurso, _)| recurso),
            None => None,
        };
        Ok(Some(DatosDeRegistro {
            campana,
            marca,
            producto: c.producto,
            fecha_evento: c.fecha_evento,
            cuenta: c.cuenta,
            pixel,
            codigo: c.codigo,
            consentimiento: c.consentimiento.map(|k| ConsentimientoPublico {
                version: k.version().to_owned(),
                texto: k.texto().to_owned(),
                cubre: k.cubre().to_vec(),
            }),
            plantilla_confirmacion: c.plantilla_confirmacion,
        }))
    }

    async fn evaluar(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        envio: &EnvioDeRespuestas,
    ) -> Result<Evaluacion, ErrorEvaluacion> {
        let landing = self
            .leer
            .landing(empresa, campana)
            .await?
            .ok_or_else(|| invalido("la campaña no tiene landing"))?;
        let anterior = if envio.completo
            && landing
                .preguntas
                .iter()
                .any(|q| q.retirada && envio.respuestas.iter().any(|(id, _)| *id == q.id.valor()))
        {
            let preguntas: Vec<_> = envio.respuestas.iter().map(|(id, _)| *id).collect();
            use crate::ports::ReglaRetirada;
            match self
                .leer
                .filtro_anterior(empresa, campana, &preguntas, landing.archivo_aprobado)
                .await?
            {
                ReglaRetirada::Auditada(filtro, minimo) => Some((filtro, minimo)),
                ReglaRetirada::Mezcla => {
                    return Err(invalido("las preguntas pertenecen a ediciones distintas"));
                }
                ReglaRetirada::Manual => None,
                ReglaRetirada::Paquete { archivo, codigo } => {
                    self.archivos
                        .regla_de_paquete(empresa, archivo, codigo, &landing.preguntas, preguntas)
                        .await
                }
            }
        } else {
            None
        };
        let mut resultado = evaluar_envio(&landing, envio, anterior)?;
        if let Some(m) = &landing.montaje
            && !m["sesion"].is_null()
        {
            let id = crate::systeme::fecha_elegida(m, envio)?;
            if let Some(id) = id {
                let c = self
                    .leer
                    .campana(empresa, campana)
                    .await?
                    .ok_or_else(|| invalido("campaña inexistente"))?;
                if m["producto"] != c.producto.to_string()
                    || !self
                        .productos
                        .agenda(empresa, c.producto)
                        .await?
                        .iter()
                        .any(|(i, t)| {
                            *i == id && m["horarios"][id.to_string()] == t.unix_timestamp_nanos().to_string()
                        })
                {
                    return Err(invalido("la fecha elegida ya no está disponible"));
                }
                resultado.fecha_elegida = Some(id);
            }
        }
        Ok(resultado)
    }

    /// Verifica firma y vigencia, y que la campaña firmada sea la del código (y no esté terminada).
    async fn validar_prueba(
        &self,
        marca: &str,
        codigo: &str,
    ) -> Result<Option<(EmpresaId, CampanaId, kernel::UsuarioId)>, ErrorAlmacen> {
        let ahora = self.entorno.ahora().unix_timestamp();
        let Ok((empresa, campana, solicitante)) = verificar_marca(&self.clave_prueba, marca, ahora) else {
            return Ok(None);
        };
        if self.empresas.estado(empresa).await? != Some(EstadoEmpresa::Activa) {
            return Ok(None);
        }
        let c = self.leer.campana(empresa, campana).await?;
        Ok(
            c.filter(|c| c.codigo == codigo && c.estado != EstadoCampana::Terminada)
                .map(|_| (empresa, campana, solicitante)),
        )
    }

    /// Guarda quién pidió la marca validada. La petición pública sigue teniendo como autor al sistema.
    async fn prueba_recibida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        solicitante: kernel::UsuarioId,
        dominio: Option<&str>,
    ) -> Result<(), ErrorAlmacen> {
        let ahora = self.entorno.ahora();
        let dominio = dominio.map(|d| d.chars().take(253).collect::<String>());
        self.guardar
            .comprobar(
                &Autor::sistema(),
                empresa,
                campana,
                &Comprobacion::Prueba(solicitante, dominio),
                ahora,
            )
            .await
            .map_err(|e| match e {
                crate::ports::ErrorGuardar::Almacen(a) => a,
                otro => ErrorAlmacen::Interno(format!("prueba recibida: {otro}")),
            })
    }

    async fn marca_invalida(&self, empresa: EmpresaId, campana: CampanaId) -> Result<(), ErrorAlmacen> {
        self.guardar.anotar_marca_invalida(empresa, campana).await
    }
}

impl<G, L, P, F, X, E, A> campanas_api::RegistroMeta for ServicioPublico<G, L, P, F, X, E, A>
where
    G: GuardarCampanas,
    L: LeerCampanas,
    P: LeerProductos,
    F: ArchivosDePagina,
    X: Entorno,
    E: ConsultaEmpresa,
    A: LeerAnuncios,
{
    /// Usa la vinculación externa y la declaración de una misma lectura. Ventas aporta la marca del producto.
    async fn formulario_meta(
        &self,
        empresa: EmpresaId,
        externo: &str,
    ) -> Result<Option<campanas_api::FormularioMeta>, ErrorAlmacen> {
        let Some(f) = self.leer.por_id_meta(empresa, externo).await? else {
            return Ok(None);
        };
        let marca = self
            .productos
            .marcas_de(empresa, &[f.producto])
            .await?
            .into_iter()
            .find(|(id, _)| *id == f.producto)
            .map(|(_, marca)| marca)
            .ok_or(ErrorAlmacen::NoDisponible)?;
        Ok(Some(campanas_api::FormularioMeta {
            campana: f.campana,
            codigo: f.codigo,
            producto: f.producto,
            marca,
            consentimiento: f.consentimiento.map(|k| ConsentimientoPublico {
                version: k.version().to_owned(),
                texto: k.texto().to_owned(),
                cubre: k.cubre().to_vec(),
            }),
        }))
    }
}
