//! El receptor único de registro (plan §9, R24 a R27 y R39). [`ServicioRegistro::recibir`] atiende `POST /l/{codigo}/registro`;
//! [`ServicioRegistro::recuperar`] repite los pasos de una fila `registro_completo` que quedó sin cerrar. Los dos llaman a
//! [`ServicioRegistro::completar`], que entrega a seguimiento y dispara los tres efectos idempotentes por lead.

use crate::ports::{
    Campanas, Confirmaciones, EnvioDeRespuestas, ErrorEntrega, ErrorEvaluar, FalloConfirmacion, FilaDeSalida,
    Inscripciones, Reserva, Salida, Seguimiento, TipoFila,
};
use crate::tope::TopeDeRegistros;
use kernel::{
    CanalConsentimiento, CoberturaConsentimiento, EmpresaId, ErrorAlmacen, FinalidadConsentimiento, MarcaId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Segundos que la fila de recuperación espera antes de que el trabajador pueda tomarla (el pedido la cierra antes).
const ESPERA_RECUPERACION: i64 = 120;
/// Largo máximo de cada campo de origen (UTM, `fbclid`…), el tope de la firma de seguimiento.
const ORIGEN_MAX: usize = 300;

/// El origen del registro (UTM y clics de Meta).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrigenPedido {
    pub utm_source: Option<String>,
    pub utm_medium: Option<String>,
    pub utm_campaign: Option<String>,
    pub utm_content: Option<String>,
    pub utm_term: Option<String>,
    pub ctwa_clid: Option<String>,
    pub fbclid: Option<String>,
    pub fbp: Option<String>,
    pub fbc: Option<String>,
}

/// Los `event_id` del Pixel del navegador, para que la Conversions API no duplique.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventIds {
    pub lead: Option<String>,
    pub complete_registration: Option<String>,
}

/// Lo que llega por `POST /l/{codigo}/registro` (el contrato único).
#[derive(Clone, PartialEq, Eq)]
pub struct PedidoRegistro {
    pub codigo: String,
    pub registro_id: Uuid,
    pub paso: i16,
    pub completo: bool,
    pub respuestas: Vec<(Uuid, Vec<String>)>,
    pub origen: OrigenPedido,
    pub event_ids: EventIds,
    pub consentimiento_version: String,
    pub acepta_privacidad: bool,
    pub marca_prueba: Option<String>,
    /// El campo trampa: si viene lleno, es un robot.
    pub trampa: Option<String>,
    /// Lo que dijo el navegador; el servidor no le cree (R25) y solo anota la diferencia.
    pub calificado_navegador: Option<bool>,
    pub puntaje_navegador: Option<i32>,
    /// La IP de la conexión (del proxy si `config` lo dice), nunca del cuerpo.
    pub ip: Option<String>,
    pub agente: Option<String>,
    /// El dominio desde el que llegó (cabecera `Origin`), para la prueba.
    pub dominio: Option<String>,
}

/// Lo ya validado que hace falta para entregar el registro y repetir sus pasos (va en la fila de recuperación).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistroValidado {
    pub empresa: Uuid,
    pub campana: Uuid,
    pub registro_id: Uuid,
    pub marca: Uuid,
    pub producto: Uuid,
    pub fecha_evento: Option<Uuid>,
    pub cuenta: Option<Uuid>,
    pub pixel: Option<Uuid>,
    pub codigo: String,
    pub nombre: String,
    pub telefono: String,
    pub correo: Option<String>,
    pub consentimiento_version: String,
    pub consentimiento_texto: String,
    pub consentimiento_cubre: Vec<(String, String)>,
    pub ip: Option<String>,
    pub agente: Option<String>,
    pub origen: OrigenPedido,
    pub respuestas: Vec<(Uuid, Vec<String>)>,
    pub calificado: Option<bool>,
    pub puntaje: Option<i32>,
    pub completo: bool,
    pub event_ids: EventIds,
    pub plantilla: Option<String>,
}

impl std::fmt::Debug for RegistroValidado {
    /// Sin datos personales.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistroValidado")
            .field("campana", &self.campana)
            .field("completo", &self.completo)
            .field("calificado", &self.calificado)
            .finish_non_exhaustive()
    }
}

impl RegistroValidado {
    /// La cobertura con los tipos de `kernel` (lo guardado ya se validó al leer la landing).
    pub fn cobertura(&self) -> Vec<CoberturaConsentimiento> {
        self.consentimiento_cubre
            .iter()
            .filter_map(|(f, c)| {
                Some(CoberturaConsentimiento {
                    finalidad: FinalidadConsentimiento::desde_texto(f)?,
                    canal: CanalConsentimiento::desde_texto(c)?,
                })
            })
            .collect()
    }

    /// Contrasta los mismos datos del envío con la decisión del primer intento, incluida en los cierres anteriores.
    fn huella(&self, calificado: Option<bool>) -> String {
        hash(
            &serde_json::json!([
                self.empresa,
                self.registro_id,
                self.campana,
                self.marca,
                self.producto,
                self.fecha_evento,
                self.respuestas,
                self.consentimiento_version,
                self.consentimiento_cubre,
                calificado,
                self.plantilla
            ])
            .to_string(),
        )
    }

    /// Una repetición usa los datos originales mientras la fila esté abierta. El cierre conserva la huella y la decisión original.
    fn contrastar(&mut self, anterior: &str) -> Result<Option<Self>, ErrorRecepcion> {
        if let Ok(original) = serde_json::from_str::<Self>(anterior) {
            return if original.huella(original.calificado) == self.huella(original.calificado) {
                Ok(Some(original))
            } else {
                Err(ErrorRecepcion::RegistroNuevo)
            };
        }
        let cierre: serde_json::Value = serde_json::from_str(anterior)
            .map_err(|_| ErrorAlmacen::Interno("recuperación de registro ilegible".into()))?;
        let calificado = match cierre.get("calificado") {
            Some(serde_json::Value::Bool(valor)) => Some(*valor),
            Some(serde_json::Value::Null) => None,
            _ => return Err(ErrorAlmacen::Interno("falta la decisión original del registro".into()).into()),
        };
        if cierre["huella"].as_str() != Some(self.huella(calificado).as_str()) {
            return Err(ErrorRecepcion::RegistroNuevo);
        }
        // El lead ya conserva su puntaje. Una evaluación distinta no lo sustituye ni dispara efectos nuevos.
        if self.calificado != calificado {
            self.calificado = calificado;
            self.puntaje = None;
        }
        match cierre["resultado"].as_str() {
            Some("hecho") => Ok(None),
            Some("sin_consentimiento") => Err(ErrorRecepcion::SinCasilla),
            Some("tope_de_intentos") => Err(ErrorAlmacen::NoDisponible.into()),
            Some("empresa_no_disponible" | "registro_cerrado") => Err(ErrorRecepcion::NoExiste),
            Some("dato_invalido") => Err(ErrorRecepcion::dato_invalido(campo_rechazado(&cierre)?)),
            _ => Err(ErrorRecepcion::RegistroNuevo),
        }
    }

    /// Guarda la huella y el motivo para reconocer un reintento. Del campo inválido solo queda el nombre (A27, R39).
    fn sin_datos(&self, resultado: &str, error: Option<&ErrorRecepcion>) -> String {
        let mut cierre = serde_json::json!({"registro_id": self.registro_id, "campana": self.campana,
            "calificado": self.calificado, "resultado": resultado, "huella": self.huella(self.calificado)});
        if let Some(ErrorRecepcion::DatoInvalido { campo, .. }) = error {
            cierre["campo"] = serde_json::json!(campo);
        }
        cierre.to_string()
    }
}

/// El 422 solo admite nombres de campo estáticos de seguimiento, sin reflejar texto arbitrario del comprobante.
fn campo_rechazado(cierre: &serde_json::Value) -> Result<&'static str, ErrorAlmacen> {
    const CAMPOS: [&str; 11] = [
        "telefono",
        "correo",
        "nombre",
        "respuestas",
        "marca_id",
        "origen",
        "version",
        "texto",
        "cubre",
        "id_externo",
        "codigo_campana",
    ];
    let recibido = cierre["campo"].as_str();
    CAMPOS
        .into_iter()
        .find(|campo| Some(*campo) == recibido)
        .ok_or_else(|| ErrorAlmacen::Interno("campo inválido en el comprobante de registro".into()))
}

/// Estado que el sitio necesita para evitar confirmaciones automáticas durante una revisión manual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EstadoRecepcion {
    Recibido,
    Revision,
}

/// Por qué no se recibió el registro (el adaptador HTTP lo traduce sin revelar si la persona existe).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErrorRecepcion {
    /// El código no es de una campaña publicada (o la empresa no está disponible): el mismo 404.
    #[error("no existe")]
    NoExiste,
    /// Sin la casilla marcada no se guarda nada (R38): 422.
    #[error("falta aceptar la política de privacidad")]
    SinCasilla,
    /// Un dato del envío no sirve: 422 con el campo.
    #[error("{campo}: {motivo}")]
    DatoInvalido { campo: &'static str, motivo: String },
    /// Pasó el tope: 429 con `Retry-After`.
    #[error("demasiados pedidos")]
    Demasiados { reintentar_en: u64 },
    /// El `registro_id` ya es de otro registro (el teléfono cambió): 409 `registro_nuevo`.
    #[error("registro nuevo")]
    RegistroNuevo,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

impl ErrorRecepcion {
    /// Reutiliza la misma respuesta de seguimiento para el primer rechazo y sus repeticiones.
    fn dato_invalido(campo: &'static str) -> Self {
        Self::DatoInvalido {
            campo,
            motivo: "el dato no es válido".into(),
        }
    }
}

impl From<ErrorEvaluar> for ErrorRecepcion {
    fn from(e: ErrorEvaluar) -> Self {
        match e {
            ErrorEvaluar::Dato { campo, motivo } => Self::DatoInvalido { campo, motivo },
            ErrorEvaluar::Almacen(a) => Self::Almacen(a),
        }
    }
}

/// Cómo terminó repetir una fila de recuperación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinRecuperacion {
    Hecho(String),
    Imposible(&'static str, String),
    Reintentar(&'static str),
}

/// El receptor y sus puertos.
pub struct ServicioRegistro<C, S, I, K, Q> {
    pub campanas: C,
    pub seguimiento: S,
    pub inscripciones: I,
    pub confirmaciones: K,
    pub salida: Q,
    pub tope: TopeDeRegistros,
}

/// Un campo de origen dentro del tope y sin caracteres de control; si no, se descarta (no es motivo para perder el registro).
fn campo_de_origen(v: Option<String>) -> Option<String> {
    v.map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty() && t.chars().count() <= ORIGEN_MAX && !t.chars().any(char::is_control))
}

/// SHA-256 en hexadecimal (para la Conversions API: el contacto viaja en hash, normalizado como pide Meta).
fn hash(t: &str) -> String {
    hex::encode(Sha256::digest(t.as_bytes()))
}

impl<C, S, I, K, Q> ServicioRegistro<C, S, I, K, Q>
where
    C: Campanas,
    S: Seguimiento,
    I: Inscripciones,
    K: Confirmaciones,
    Q: Salida,
{
    /// Recibe un registro en el orden fijo del plan §9 (lo barato primero). El 202 indica el estado del envío, sin revelar la existencia del contacto.
    pub async fn recibir(&self, p: PedidoRegistro) -> Result<EstadoRecepcion, ErrorRecepcion> {
        if p.trampa.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            tracing::info!("registro con el campo trampa lleno: se responde igual y no se guarda nada");
            return Ok(EstadoRecepcion::Recibido);
        }
        let prueba = match p.marca_prueba.as_deref() {
            Some(marca) => self.campanas.validar_prueba(marca, &p.codigo).await?,
            None => None,
        };
        let (empresa, campana) = match prueba {
            Some((e, c, _)) => (e, c),
            None => self
                .campanas
                .ubicar(&p.codigo)
                .await?
                .ok_or(ErrorRecepcion::NoExiste)?,
        };
        if !p.acepta_privacidad {
            return Err(ErrorRecepcion::SinCasilla);
        }
        let datos = self
            .campanas
            .datos(empresa, campana)
            .await?
            .ok_or(ErrorRecepcion::NoExiste)?;
        let consentimiento = datos.consentimiento.clone().ok_or(ErrorRecepcion::NoExiste)?;
        if p.consentimiento_version != consentimiento.version {
            return Err(ErrorRecepcion::DatoInvalido {
                campo: "consentimiento_version",
                motivo: "la versión no es la de la landing: recarga la página".into(),
            });
        }
        let _turno = self
            .tope
            .entrar(campana)
            .map_err(|s| ErrorRecepcion::Demasiados { reintentar_en: s })?;
        let envio = EnvioDeRespuestas {
            paso: p.paso,
            completo: p.completo,
            respuestas: p.respuestas.clone(),
        };
        let eval = self.campanas.evaluar(empresa, campana, &envio).await?;
        // Un ensayo también valida la versión, las respuestas y el tope. Solo el completo acredita el paso 6.
        if let Some((_, _, solicitante)) = prueba {
            if p.completo {
                self.campanas
                    .prueba_recibida(empresa, campana, solicitante, p.dominio.as_deref())
                    .await?;
            }
            return Ok(EstadoRecepcion::Recibido);
        }
        if p.marca_prueba.is_some() {
            self.campanas.marca_invalida(empresa, campana).await?;
        }
        if p.completo
            && (p.calificado_navegador.is_some_and(|c| Some(c) != eval.calificado)
                || p.puntaje_navegador.is_some_and(|x| Some(x) != eval.puntaje))
        {
            tracing::info!(campana = %campana.valor(), calificado_servidor = ?eval.calificado, calificado_navegador = ?p.calificado_navegador,
                "la calificación del navegador difiere de la del servidor: manda el servidor");
        }
        let o = p.origen;
        let mut registro = RegistroValidado {
            empresa: empresa.valor(),
            campana: campana.valor(),
            registro_id: p.registro_id,
            marca: datos.marca.valor(),
            producto: datos.producto,
            fecha_evento: eval.fecha_elegida.or(datos.fecha_evento),
            cuenta: datos.cuenta,
            pixel: datos.pixel,
            codigo: datos.codigo,
            nombre: eval.nombre,
            telefono: eval.telefono,
            correo: eval.correo,
            consentimiento_version: consentimiento.version,
            consentimiento_texto: consentimiento.texto,
            consentimiento_cubre: consentimiento
                .cubre
                .iter()
                .map(|k| {
                    (
                        k.finalidad.como_texto().to_owned(),
                        k.canal.como_texto().to_owned(),
                    )
                })
                .collect(),
            ip: p.ip,
            agente: campo_de_origen(p.agente),
            origen: OrigenPedido {
                utm_source: campo_de_origen(o.utm_source),
                utm_medium: campo_de_origen(o.utm_medium),
                utm_campaign: campo_de_origen(o.utm_campaign),
                utm_content: campo_de_origen(o.utm_content),
                utm_term: campo_de_origen(o.utm_term),
                ctwa_clid: campo_de_origen(o.ctwa_clid),
                fbclid: campo_de_origen(o.fbclid),
                fbp: campo_de_origen(o.fbp),
                fbc: campo_de_origen(o.fbc),
            },
            respuestas: eval
                .respuestas
                .iter()
                .map(|(id, v)| (id.valor(), v.clone()))
                .collect(),
            calificado: eval.calificado,
            puntaje: eval.puntaje,
            completo: p.completo,
            event_ids: EventIds {
                lead: campo_de_origen(p.event_ids.lead),
                complete_registration: campo_de_origen(p.event_ids.complete_registration),
            },
            plantilla: datos.plantilla_confirmacion,
        };
        let fila = self.preparar_recuperacion(&mut registro).await?;
        let (resultado, motivo) = match self.completar(&registro).await {
            Ok(()) => (Ok(()), None),
            Err(Fallo::Definitivo(motivo, error)) => (Err(error), Some(motivo)),
            Err(Fallo::Reintentable(_, error)) => return Err(error),
        };
        if let Some(original) = fila {
            let cierre = registro.sin_datos(motivo.unwrap_or("hecho"), resultado.as_ref().err());
            self.salida.cerrar(&original, &cierre, motivo).await?;
        }
        resultado?;
        Ok(if registro.completo && registro.calificado.is_none() {
            EstadoRecepcion::Revision
        } else {
            EstadoRecepcion::Recibido
        })
    }

    /// Antes de entregar un completo, reserva su fila o recupera el envío validado del primer intento.
    async fn preparar_recuperacion(
        &self,
        registro: &mut RegistroValidado,
    ) -> Result<Option<FilaDeSalida>, ErrorRecepcion> {
        if !registro.completo {
            return Ok(None);
        }
        let mut fila = FilaDeSalida {
            empresa: EmpresaId::desde(registro.empresa),
            tipo: TipoFila::RegistroCompleto,
            entidad: registro.registro_id,
            contenido: serde_json::to_string(&registro)
                .map_err(|e| ErrorAlmacen::Interno(format!("registro: {e}")))?,
            espera_segundos: ESPERA_RECUPERACION,
        };
        if !self.salida.encolar(&fila).await? {
            fila.contenido = self
                .salida
                .recuperacion(fila.empresa, fila.entidad)
                .await?
                .ok_or(ErrorAlmacen::NoDisponible)?;
            let Some(original) = registro.contrastar(&fila.contenido)? else {
                // Una entrega ya cerrada también reintenta los efectos idempotentes (A78).
                return Ok(None);
            };
            *registro = original;
        }
        Ok(Some(fila))
    }

    /// Solo repite un registro completo que coincida con la empresa y la clave de la fila tomada.
    pub async fn recuperar(&self, empresa: EmpresaId, entidad: Uuid, contenido: &str) -> FinRecuperacion {
        let Some(registro) = serde_json::from_str::<RegistroValidado>(contenido)
            .ok()
            .filter(|r| r.completo && r.empresa == empresa.valor() && r.registro_id == entidad)
        else {
            return FinRecuperacion::Imposible("contenido_ilegible", "{}".into());
        };
        match self.completar(&registro).await {
            Ok(()) => FinRecuperacion::Hecho(registro.sin_datos("hecho", None)),
            Err(Fallo::Definitivo(motivo, error)) => {
                FinRecuperacion::Imposible(motivo, registro.sin_datos(motivo, Some(&error)))
            }
            Err(Fallo::Reintentable(motivo, _)) => FinRecuperacion::Reintentar(motivo),
        }
    }

    /// El contenido de la fila sin datos personales (al tope de intentos).
    pub fn sin_datos(contenido: &str) -> String {
        serde_json::from_str::<RegistroValidado>(contenido)
            .map_or_else(|_| "{}".into(), |r| r.sin_datos("tope_de_intentos", None))
    }

    /// Entrega a seguimiento y, si el envío es completo y calificado, intenta SIEMPRE los tres efectos (también con
    /// `SinCambios`: R39 y A60). Un parcial no dispara ninguno. Cada llamador cierra su propio intento.
    async fn completar(&self, r: &RegistroValidado) -> Result<(), Fallo> {
        let empresa = EmpresaId::desde(r.empresa);
        let entregado = self
            .seguimiento
            .registrar(empresa, r)
            .await
            .map_err(Fallo::de_entrega)?;
        tracing::info!(campana = %r.campana, resultado = ?entregado.resultado, completo = r.completo, "registro de landing entregado a seguimiento");
        if !r.completo {
            return Ok(());
        }
        if r.calificado == Some(true) {
            let mut variables = vec![r.nombre.split_whitespace().next().unwrap_or_default().to_owned()];
            if let Some(fecha) = r.fecha_evento {
                match self
                    .inscripciones
                    .inscribir(r, &entregado, fecha)
                    .await
                    .map_err(|e| Fallo::Reintentable("inscripcion", e.into()))?
                {
                    Reserva::Inscrita { evento, fecha, sede } => variables.extend([evento, fecha, sede]),
                    // Nunca confirmar una plaza que no se reservó. Conservar el registro para recuperación.
                    Reserva::SinCupo => {
                        return Err(Fallo::Reintentable("sin_cupo", ErrorAlmacen::NoDisponible.into()));
                    }
                    Reserva::Cerrada => {
                        return Err(Fallo::Definitivo("registro_cerrado", ErrorRecepcion::NoExiste));
                    }
                }
            }
            self.conversiones(empresa, r, entregado.lead).await?;
            self.confirmar(empresa, r, entregado.lead, variables).await?;
        }
        Ok(())
    }

    /// Las dos filas de la Conversions API (`Lead` y `CompleteRegistration`) con los `event_id` del navegador (si no llegaron,
    /// unos nuevos) y el contacto en hash; únicas por (empresa, tipo, lead). Las envía B3.
    async fn conversiones(&self, empresa: EmpresaId, r: &RegistroValidado, lead: Uuid) -> Result<(), Fallo> {
        let telefono: String = r.telefono.chars().filter(char::is_ascii_digit).collect();
        let correo = r.correo.as_deref().map(|c| hash(&c.trim().to_lowercase()));
        for (tipo, nombre, event_id) in [
            (TipoFila::MetaLead, "Lead", r.event_ids.lead.clone()),
            (
                TipoFila::MetaRegistroCompleto,
                "CompleteRegistration",
                r.event_ids.complete_registration.clone(),
            ),
        ] {
            let contenido = serde_json::json!({
                "event_name": nombre,
                "event_id": event_id.unwrap_or_else(|| Uuid::now_v7().to_string()),
                "campana": r.campana,
                "cuenta": r.cuenta,
                "pixel": r.pixel,
                "client_user_agent": r.agente,
                "ph": hash(&telefono),
                "em": correo,
                "fbp": r.origen.fbp,
                "fbc": r.origen.fbc,
                "client_ip_address": r.ip,
            });
            let fila = FilaDeSalida {
                empresa,
                tipo,
                entidad: lead,
                contenido: contenido.to_string(),
                espera_segundos: 0,
            };
            self.salida
                .encolar(&fila)
                .await
                .map_err(|e| Fallo::Reintentable("conversiones", e.into()))?;
        }
        Ok(())
    }

    /// La confirmación por WhatsApp, con cobertura de ese canal y plantilla de la campaña: idempotente con la clave `confirmacion:{lead}`. Si no se
    /// puede (la marca sin número o la plantilla no aprobada) queda en las trazas y no se reintenta.
    async fn confirmar(
        &self,
        empresa: EmpresaId,
        r: &RegistroValidado,
        lead: Uuid,
        variables: Vec<String>,
    ) -> Result<(), Fallo> {
        if !r
            .cobertura()
            .iter()
            .any(|c| c.canal == CanalConsentimiento::Whatsapp)
        {
            return Ok(());
        }
        let Some(plantilla) = r.plantilla.as_deref() else {
            return Ok(());
        };
        let clave = format!("confirmacion:{lead}");
        match self
            .confirmaciones
            .encolar(
                empresa,
                MarcaId::desde(r.marca),
                &r.telefono,
                plantilla,
                variables,
                &clave,
            )
            .await
        {
            Ok(()) => Ok(()),
            Err(FalloConfirmacion::NoSePuede(motivo)) => {
                tracing::warn!(campana = %r.campana, motivo, "la confirmación por WhatsApp no se pudo encolar");
                Ok(())
            }
            Err(FalloConfirmacion::Almacen(a)) => Err(Fallo::Reintentable("confirmacion", a.into())),
        }
    }
}

/// Un fallo al completar: definitivo (un dato que no sirve) o que se puede reintentar.
enum Fallo {
    Definitivo(&'static str, ErrorRecepcion),
    Reintentable(&'static str, ErrorRecepcion),
}

impl Fallo {
    /// Traduce el error de seguimiento: lo que no es de la base no se arregla reintentando.
    fn de_entrega(e: ErrorEntrega) -> Self {
        match e {
            ErrorEntrega::SinConsentimiento => {
                Self::Definitivo("sin_consentimiento", ErrorRecepcion::SinCasilla)
            }
            ErrorEntrega::DatoInvalido(campo) => {
                Self::Definitivo("dato_invalido", ErrorRecepcion::dato_invalido(campo))
            }
            ErrorEntrega::EmpresaNoDisponible => {
                Self::Definitivo("empresa_no_disponible", ErrorRecepcion::NoExiste)
            }
            ErrorEntrega::IdExternoDeOtroRegistro => {
                Self::Definitivo("registro_nuevo", ErrorRecepcion::RegistroNuevo)
            }
            ErrorEntrega::Almacen(a) => Self::Reintentable("seguimiento", a.into()),
        }
    }
}

/// Recibir un registro: lo que usa el adaptador HTTP del receptor.
pub trait RecibirRegistros: Send + Sync {
    fn recibir(
        &self,
        pedido: PedidoRegistro,
    ) -> impl std::future::Future<Output = Result<EstadoRecepcion, ErrorRecepcion>> + Send;
}

impl<C, S, I, K, Q> RecibirRegistros for ServicioRegistro<C, S, I, K, Q>
where
    C: Campanas,
    S: Seguimiento,
    I: Inscripciones,
    K: Confirmaciones,
    Q: Salida,
{
    async fn recibir(&self, pedido: PedidoRegistro) -> Result<EstadoRecepcion, ErrorRecepcion> {
        ServicioRegistro::recibir(self, pedido).await
    }
}
