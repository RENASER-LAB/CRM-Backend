//! Adaptadores de salida de captación: llaman a las API públicas de campañas, seguimiento, chats y webhooks (nunca a sus
//! tablas, ARCH-04) y traducen sus tipos a los de los puertos. Captación no tiene esquema ni migraciones. También ofrece al
//! trabajador de webhooks el procesador de las filas `registro_completo` ([`RecuperarRegistros`]).

mod conversiones;
pub use conversiones::ConversionesMeta;

use campanas_api::{EnvioDeRespuestas as EnvioApi, ErrorEvaluacion, RegistroEnCampanas};
use captacion_application::{
    Campanas, Confirmaciones, ConsentimientoCampana, DatosCampana, Entregado, EnvioDeRespuestas,
    ErrorEntrega, ErrorEvaluar, Evaluado, FalloConfirmacion, FilaDeSalida, FinRecuperacion, Inscripciones,
    RegistroValidado, Reserva, ResultadoEntrega, Salida, Seguimiento, ServicioRegistro, TipoFila,
};
use conversaciones_api::{EncolarPlantilla, ErrorEncolarPlantilla};
use kernel::{CampanaId, EmpresaId, ErrorAlmacen, MarcaId, PreguntaId};
use seguimiento_api::{
    ConsentimientoLanding, ErrorRegistro, OrigenLanding, RegistrarDesdeLanding, RegistroLanding,
    RespuestaLanding, ResultadoRegistro, ViaLead,
};
use std::sync::Arc;
use uuid::Uuid;
use webhooks_api::{ColaDeSalida, EventoSalida, FinDeSalida, ProcesadorDeSalida, SalidaTomada, TipoSalida};

/// Campañas por [`RegistroEnCampanas`].
pub struct CampanasPorApi<R>(pub Arc<R>);

impl<R: RegistroEnCampanas> Campanas for CampanasPorApi<R> {
    async fn ubicar(&self, codigo: &str) -> Result<Option<(EmpresaId, CampanaId)>, ErrorAlmacen> {
        self.0.ubicar_publica(codigo).await
    }

    async fn datos(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Option<DatosCampana>, ErrorAlmacen> {
        Ok(self
            .0
            .para_registro(empresa, campana)
            .await?
            .map(|d| DatosCampana {
                marca: d.marca,
                producto: d.producto,
                fecha_evento: d.fecha_evento,
                cuenta: d.cuenta,
                pixel: d.pixel,
                codigo: d.codigo,
                consentimiento: d.consentimiento.map(|c| ConsentimientoCampana {
                    version: c.version,
                    texto: c.texto,
                    cubre: c.cubre,
                }),
                plantilla_confirmacion: d.plantilla_confirmacion,
            }))
    }

    async fn evaluar(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        envio: &EnvioDeRespuestas,
    ) -> Result<Evaluado, ErrorEvaluar> {
        let e = EnvioApi {
            paso: envio.paso,
            completo: envio.completo,
            respuestas: envio.respuestas.clone(),
        };
        match self.0.evaluar(empresa, campana, &e).await {
            Ok(v) => Ok(Evaluado {
                fecha_elegida: v.fecha_elegida,
                nombre: v.nombre,
                telefono: v.telefono,
                correo: v.correo,
                respuestas: v.respuestas,
                calificado: v.calificado,
                puntaje: v.puntaje,
            }),
            Err(ErrorEvaluacion::DatoInvalido { campo, motivo }) => Err(ErrorEvaluar::Dato { campo, motivo }),
            Err(ErrorEvaluacion::Almacen(a)) => Err(ErrorEvaluar::Almacen(a)),
        }
    }

    async fn validar_prueba(
        &self,
        marca: &str,
        codigo: &str,
    ) -> Result<Option<(EmpresaId, CampanaId, kernel::UsuarioId)>, ErrorAlmacen> {
        self.0.validar_prueba(marca, codigo).await
    }

    async fn prueba_recibida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        solicitante: kernel::UsuarioId,
        dominio: Option<&str>,
    ) -> Result<(), ErrorAlmacen> {
        self.0
            .prueba_recibida(empresa, campana, solicitante, dominio)
            .await
    }

    async fn marca_invalida(&self, empresa: EmpresaId, campana: CampanaId) -> Result<(), ErrorAlmacen> {
        self.0.marca_invalida(empresa, campana).await
    }
}

/// Seguimiento por [`RegistrarDesdeLanding`] (la firma real de la spec 027): vía `Landing`, `id_externo = registro_id`, la marca y
/// el producto de la campaña, el consentimiento de la landing con la IP de la conexión y el origen.
pub struct SeguimientoPorApi<S>(pub Arc<S>);

impl<S: RegistrarDesdeLanding> Seguimiento for SeguimientoPorApi<S> {
    async fn registrar(&self, empresa: EmpresaId, r: &RegistroValidado) -> Result<Entregado, ErrorEntrega> {
        let o = &r.origen;
        let registro = RegistroLanding {
            id_externo: r.registro_id.to_string(),
            via: ViaLead::Landing,
            marca_id: MarcaId::desde(r.marca),
            campana_id: Some(CampanaId::desde(r.campana)),
            producto_id: Some(r.producto),
            codigo_campana: Some(r.codigo.clone()),
            nombre: r.nombre.clone(),
            telefono: r.telefono.clone(),
            correo: r.correo.clone(),
            consentimiento: ConsentimientoLanding {
                version: r.consentimiento_version.clone(),
                texto: r.consentimiento_texto.clone(),
                ip: r.ip.as_deref().and_then(|i| i.parse().ok()),
                otorgado: true,
                cubre: r.cobertura(),
            },
            origen: OrigenLanding {
                utm_source: o.utm_source.clone(),
                utm_medium: o.utm_medium.clone(),
                utm_campaign: o.utm_campaign.clone(),
                utm_content: o.utm_content.clone(),
                utm_term: o.utm_term.clone(),
                ctwa_clid: o.ctwa_clid.clone(),
                fbclid: o.fbclid.clone(),
                fbp: o.fbp.clone(),
                fbc: o.fbc.clone(),
            },
            respuestas: r
                .respuestas
                .iter()
                .map(|(id, valores)| RespuestaLanding {
                    pregunta_id: PreguntaId::desde(*id),
                    valores: valores.clone(),
                })
                .collect(),
            calificado: r.calificado,
            puntaje: r.puntaje,
            completo: r.completo,
        };
        match self.0.registrar(empresa, registro).await {
            Ok(l) => Ok(Entregado {
                lead: l.lead.valor(),
                contacto: l.contacto.valor(),
                resultado: match l.resultado {
                    ResultadoRegistro::Creado { completo } => ResultadoEntrega::Creado { completo },
                    ResultadoRegistro::Completado => ResultadoEntrega::Completado,
                    ResultadoRegistro::SinCambios => ResultadoEntrega::SinCambios,
                },
            }),
            Err(ErrorRegistro::SinConsentimiento) => Err(ErrorEntrega::SinConsentimiento),
            Err(ErrorRegistro::DatoInvalido { campo }) => Err(ErrorEntrega::DatoInvalido(campo)),
            Err(ErrorRegistro::EmpresaNoDisponible) => Err(ErrorEntrega::EmpresaNoDisponible),
            Err(ErrorRegistro::IdExternoDeOtroRegistro) => Err(ErrorEntrega::IdExternoDeOtroRegistro),
            Err(ErrorRegistro::Almacen(a)) => Err(ErrorEntrega::Almacen(a)),
        }
    }
}

/// Convierte los ids de seguimiento y campañas a los tipos de eventos, sin leer sus tablas.
pub struct InscripcionesPorApi<I>(pub Arc<I>);

impl<I: eventos_api::InscribirDesdeLanding> Inscripciones for InscripcionesPorApi<I> {
    /// Solicita el cupo con los datos del servidor. Solo una inscripción real permite continuar.
    async fn inscribir(
        &self,
        r: &RegistroValidado,
        entrega: &Entregado,
        fecha: Uuid,
    ) -> Result<Reserva, ErrorAlmacen> {
        use eventos_api::{FechaEventoId, LeadId, ProductoId, RegistroDeEvento, ResultadoDeInscripcion};
        let registro = RegistroDeEvento {
            empresa: EmpresaId::desde(r.empresa),
            marca: MarcaId::desde(r.marca),
            producto: ProductoId::desde(r.producto),
            fecha: FechaEventoId::desde(fecha),
            lead: LeadId::desde(entrega.lead),
            contacto: kernel::ContactoId::desde(entrega.contacto),
        };
        Ok(match self.0.inscribir_desde_landing(registro).await? {
            ResultadoDeInscripcion::Inscrita { evento, fecha, sede } => {
                Reserva::Inscrita { evento, fecha, sede }
            }
            ResultadoDeInscripcion::Cerrada => Reserva::Cerrada,
            ResultadoDeInscripcion::SinCupo => Reserva::SinCupo,
        })
    }
}

/// La confirmación por WhatsApp con [`EncolarPlantilla`] (idempotente por su clave).
pub struct ConfirmacionesPorApi<E>(pub Arc<E>);

impl<E: EncolarPlantilla> Confirmaciones for ConfirmacionesPorApi<E> {
    async fn encolar(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        telefono: &str,
        plantilla: &str,
        variables: Vec<String>,
        clave: &str,
    ) -> Result<(), FalloConfirmacion> {
        match self
            .0
            .encolar(empresa, marca, telefono, plantilla, variables, Some(clave))
            .await
        {
            Ok(_) => Ok(()),
            Err(ErrorEncolarPlantilla::Almacen(a)) => Err(FalloConfirmacion::Almacen(a)),
            Err(ErrorEncolarPlantilla::SinNumero) => Err(FalloConfirmacion::NoSePuede("sin_numero")),
            Err(ErrorEncolarPlantilla::PlantillaNoDisponible) => {
                Err(FalloConfirmacion::NoSePuede("plantilla_no_disponible"))
            }
            Err(ErrorEncolarPlantilla::TelefonoInvalido) => {
                Err(FalloConfirmacion::NoSePuede("telefono_invalido"))
            }
            Err(ErrorEncolarPlantilla::EmpresaNoExiste | ErrorEncolarPlantilla::EmpresaSuspendida) => {
                Err(FalloConfirmacion::NoSePuede("empresa_no_disponible"))
            }
            Err(ErrorEncolarPlantilla::VariablesInvalidas(_) | ErrorEncolarPlantilla::ClaveInvalida(_)) => {
                Err(FalloConfirmacion::NoSePuede("dato_invalido"))
            }
        }
    }
}

/// El tipo de la cola de webhooks.
fn tipo(t: TipoFila) -> TipoSalida {
    match t {
        TipoFila::MetaLead => TipoSalida::MetaLead,
        TipoFila::MetaRegistroCompleto => TipoSalida::MetaRegistroCompleto,
        TipoFila::RegistroCompleto => TipoSalida::RegistroCompleto,
    }
}

/// La cola de salida por [`ColaDeSalida`].
pub struct SalidaPorApi<Q>(pub Arc<Q>);

impl<Q: ColaDeSalida> Salida for SalidaPorApi<Q> {
    /// Pide únicamente la recuperación del registro a la API de webhooks.
    async fn recuperacion(&self, empresa: EmpresaId, registro: Uuid) -> Result<Option<String>, ErrorAlmacen> {
        self.0.recuperacion(empresa, registro).await
    }

    /// Encola en webhooks por la misma clave que comprueba el cierre.
    async fn encolar(&self, f: &FilaDeSalida) -> Result<bool, ErrorAlmacen> {
        self.0.encolar(&evento_de(f)).await
    }

    /// Pasa al cierre la fila original para descartar una respuesta tardía.
    async fn cerrar(
        &self,
        original: &FilaDeSalida,
        contenido: &str,
        error: Option<&'static str>,
    ) -> Result<(), ErrorAlmacen> {
        self.0.cerrar(&evento_de(original), contenido, error).await
    }
}

/// Traduce la fila de captación al contrato de webhooks para encolar y cerrar.
fn evento_de(f: &FilaDeSalida) -> EventoSalida {
    EventoSalida {
        empresa: f.empresa,
        tipo: tipo(f.tipo),
        entidad: f.entidad,
        contenido: f.contenido.clone(),
        espera_segundos: f.espera_segundos,
    }
}

/// El procesador de las filas `registro_completo` para el trabajador de webhooks: repite los pasos con
/// [`ServicioRegistro::recuperar`].
pub struct RecuperarRegistros<C, S, I, K, Q>(pub Arc<ServicioRegistro<C, S, I, K, Q>>);

impl<C, S, I, K, Q> ProcesadorDeSalida for RecuperarRegistros<C, S, I, K, Q>
where
    C: Campanas,
    S: Seguimiento,
    I: Inscripciones,
    K: Confirmaciones,
    Q: Salida,
{
    fn tipos(&self) -> &'static [TipoSalida] {
        &[TipoSalida::RegistroCompleto]
    }

    /// Envía la identidad de la fila por separado para contrastarla con el contenido antes de entregar el registro.
    async fn procesar(&self, fila: &SalidaTomada) -> FinDeSalida {
        match self
            .0
            .recuperar(fila.empresa, fila.entidad, &fila.contenido)
            .await
        {
            FinRecuperacion::Hecho(c) => FinDeSalida::Hecho {
                contenido_sin_datos: c,
            },
            FinRecuperacion::Imposible(motivo, c) => FinDeSalida::Imposible {
                motivo,
                contenido_sin_datos: c,
            },
            FinRecuperacion::Reintentar(motivo) => FinDeSalida::Reintentar { motivo },
        }
    }

    fn sin_datos(&self, fila: &SalidaTomada) -> String {
        ServicioRegistro::<C, S, I, K, Q>::sin_datos(&fila.contenido)
    }
}

pub mod avisos;
