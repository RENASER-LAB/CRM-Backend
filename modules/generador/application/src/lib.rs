//! Solicitud, consulta y ejecución de una página. Cada espera de diseño ocurre fuera de la transacción de la cola.
pub mod diseno;
pub mod revision;
pub use generador_domain::ajustes::Ajustes;
pub mod cuestionario;
mod editor;
mod fotos;
use generador_domain::{Dato, validar_contexto, validar_fuentes};
pub use generador_domain::{Referencia, Seleccion};
use kernel::{Actor, EmpresaId, ErrorAlmacen, UsuarioId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub struct Destino {
    pub empresa: EmpresaId,
    pub campana: Uuid,
}

#[derive(Debug)]
pub enum Error {
    SinCupo(time::OffsetDateTime),
    NoExiste,
    SinPermiso,
    Dato(&'static str, &'static str),
    Conflicto,
    Almacen(ErrorAlmacen),
}

impl From<ErrorAlmacen> for Error {
    /// La capa HTTP ya sabe traducir los errores de almacenamiento.
    fn from(e: ErrorAlmacen) -> Self {
        Self::Almacen(e)
    }
}
impl From<Dato> for Error {
    /// Conserva el campo que debe corregir la persona.
    fn from(e: Dato) -> Self {
        Self::Dato(e.0, e.1)
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct Informe {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub archivos: Vec<Uuid>,
    pub etapa: String,
    pub avisos: Vec<String>,
    pub motivo: Option<String>,
}

pub struct Trabajo {
    pub id: Uuid,
    pub destino: Destino,
    pub usuario: UsuarioId,
    pub seleccion: Seleccion,
    pub intento: i16,
    pub abandonos: i16,
    pub estado: String,
    pub informe: Informe,
}

pub struct Material {
    pub marca: kernel::MarcaId,
    pub contexto: Value,
    pub version: i32,
    pub anterior: Option<Uuid>,
}

pub enum Cambio {
    Avance,
    Terminado,
    Fallido,
    Espera(time::OffsetDateTime),
}

pub enum Accion {
    Generar(Seleccion),
    Reintentar(Uuid),
    Cambios(Uuid, String),
}

pub enum Archivo {
    Zip,
    Portada,
    Gracias,
}

pub trait Puertos: Send + Sync {
    /// Comprueba empresa, marca, permiso y estado de la campaña antes de proponer.
    fn autorizar_propuesta(
        &self,
        actor: &Actor,
        d: Destino,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    /// Valida el borrador con las reglas de campañas.
    fn validar_propuesta(&self, preguntas: &[cuestionario::Pregunta]) -> Result<(), Error>;

    /// La simulación no persiste el resultado hasta comprobar otra vez el permiso.
    fn simular_foto(&self, t: &Trabajo, numero: u8) -> impl Future<Output = Result<Vec<u8>, Error>> + Send;
    /// Guarda únicamente el PNG recién autorizado.
    fn guardar_foto(&self, t: &Trabajo, png: Vec<u8>) -> impl Future<Output = Result<Uuid, Error>> + Send;
    /// Lee únicamente la foto ligada a un trabajo ya comprobado.
    fn leer_foto(&self, d: Destino, archivo: Uuid) -> impl Future<Output = Result<Vec<u8>, Error>> + Send;
    /// Anuncios decide si la autorización sigue vigente al aprobar.
    fn incorporar_foto(
        &self,
        a: &Actor,
        t: &Trabajo,
        marca: kernel::MarcaId,
        archivo: Uuid,
    ) -> impl Future<Output = Result<Uuid, Error>> + Send;

    /// Campañas verifica la autorización y persiste el cambio.
    fn guardar_ajustes(
        &self,
        actor: &Actor,
        d: Destino,
        version: i32,
        ajustes: &Ajustes,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Comprueba el permiso de campaña y carga solo el material solicitado.
    fn material(
        &self,
        actor: &Actor,
        d: Destino,
        seleccion: Option<&Seleccion>,
        escritura: bool,
    ) -> impl Future<Output = Result<Material, Error>> + Send;
    /// Carga los permisos actuales del solicitante.
    fn actor(&self, usuario: UsuarioId) -> impl Future<Output = Result<Actor, ErrorAlmacen>> + Send;
    /// Guarda en la cola con clave de idempotencia.
    fn encolar(
        &self,
        actor: &Actor,
        d: Destino,
        clave: Uuid,
        seleccion: &Seleccion,
    ) -> impl Future<Output = Result<Uuid, Error>> + Send;
    /// Consulta por destino e identificador.
    fn ver(&self, d: Destino, id: Uuid) -> impl Future<Output = Result<Trabajo, Error>> + Send;
    /// Recupera el pedido del solicitante después de perder la primera respuesta.
    fn recuperar(
        &self,
        usuario: UsuarioId,
        d: Destino,
        clave: Uuid,
        imagen: bool,
    ) -> impl Future<Output = Result<Trabajo, Error>> + Send;
    /// Solo se cancela antes de la entrega.
    fn cancelar(&self, actor: &Actor, d: Destino, id: Uuid)
    -> impl Future<Output = Result<(), Error>> + Send;
    /// Reserva el siguiente intento.
    fn tomar(&self) -> impl Future<Output = Result<Option<Trabajo>, ErrorAlmacen>> + Send;
    /// Devuelve falso si ya no se posee el intento.
    fn registrar(&self, t: &Trabajo, c: Cambio) -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
    /// Prepara el paquete del kit fuera de la base.
    fn empaquetar(
        &self,
        actor: &Actor,
        destino: Destino,
        material: &Material,
        fuentes: BTreeMap<String, String>,
        avisos: &mut Vec<String>,
    ) -> impl Future<Output = Result<Vec<u8>, Error>> + Send;
    /// Solo campañas puede dejar un paquete en edición.
    fn entregada(&self, d: Destino, trabajo: Uuid)
    -> impl Future<Output = Result<bool, ErrorAlmacen>> + Send;
    /// Campañas confirma el trabajo junto con la edición.
    fn entregar(
        &self,
        actor: &Actor,
        d: Destino,
        trabajo: Uuid,
        m: Material,
        paquete: Vec<u8>,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    /// La vista previa y las fuentes requieren sesión.
    fn descargar(
        &self,
        actor: &Actor,
        d: Destino,
        archivo: Archivo,
    ) -> impl Future<Output = Result<Vec<u8>, Error>> + Send;
}

pub struct Servicio<P>(pub P);

impl<P: Puertos> Servicio<P> {
    /// Los cambios conservan la selección original. Reintentar exige una generación fallida o cancelada.
    pub async fn pedir(
        &self,
        actor: &Actor,
        d: Destino,
        clave: Uuid,
        accion: Accion,
    ) -> Result<Trabajo, Error> {
        self.0.material(actor, d, None, true).await?;
        let mut seleccion = match accion {
            Accion::Generar(s) => s,
            Accion::Reintentar(id) => {
                let previa = self.0.ver(d, id).await?;
                if !matches!(previa.estado.as_str(), "fallido" | "cancelado") {
                    return Err(Error::Conflicto);
                }
                previa.seleccion
            }
            Accion::Cambios(id, indicaciones) => {
                let previa = self.0.ver(d, id).await?;
                if previa.estado != "terminado" {
                    return Err(Error::Conflicto);
                }
                if indicaciones.trim().is_empty() {
                    return Err(Error::Dato(
                        "indicaciones",
                        "Describe el cambio que quieres hacer.",
                    ));
                }
                Seleccion {
                    indicaciones,
                    ..previa.seleccion
                }
            }
        };
        seleccion.validar()?;
        let m = self.0.material(actor, d, Some(&seleccion), true).await?;
        if seleccion.cantidad_fotos_ia.is_none() {
            validar_contexto(&m.contexto)?;
        }
        seleccion.origen = Some(generador_domain::Origen {
            version: m.version,
            archivo: m.anterior,
        });
        let id = self.0.encolar(actor, d, clave, &seleccion).await?;
        self.0.ver(d, id).await
    }

    /// Se requiere acceso actual, aunque quien consulta haya creado el trabajo.
    pub async fn ver(&self, actor: &Actor, d: Destino, id: Uuid) -> Result<Trabajo, Error> {
        self.0.material(actor, d, None, false).await?;
        self.0.ver(d, id).await
    }

    /// La recuperación por clave exige tanto la sesión original como visibilidad de la campaña.
    pub async fn recuperar(
        &self,
        actor: &Actor,
        d: Destino,
        clave: Uuid,
        imagen: bool,
    ) -> Result<Trabajo, Error> {
        self.0.material(actor, d, None, false).await?;
        self.0
            .recuperar(actor.usuario.ok_or(Error::NoExiste)?, d, clave, imagen)
            .await
    }

    /// Distingue trabajo ajeno de transición incompatible antes de intentar cancelar.
    pub async fn cancelar(&self, actor: &Actor, d: Destino, id: Uuid) -> Result<Trabajo, Error> {
        self.0.material(actor, d, None, true).await?;
        self.0.ver(d, id).await?;
        self.0.cancelar(actor, d, id).await?;
        self.0.ver(d, id).await
    }

    /// Solo las páginas del kit pueden usarse como vista previa.
    pub async fn descargar(&self, actor: &Actor, d: Destino, archivo: Archivo) -> Result<Vec<u8>, Error> {
        self.0.descargar(actor, d, archivo).await
    }

    /// La reserva se pierde si se cancela o se retoma el trabajo mientras esperaba.
    async fn avanzar(&self, t: &mut Trabajo, etapa: &str) -> Result<(), Error> {
        t.informe.etapa = etapa.into();
        if !self.0.registrar(t, Cambio::Avance).await? {
            return Err(Error::Conflicto);
        }
        Ok(())
    }

    /// Comprueba de nuevo los permisos y los datos después de la composición y antes de la entrega.
    async fn generar(&self, t: &mut Trabajo) -> Result<(), Error> {
        self.avanzar(t, "validando").await?;
        let actor = self.0.actor(t.usuario).await?;
        t.seleccion.validar()?;
        self.avanzar(t, "medios").await?;
        let m = self
            .0
            .material(&actor, t.destino, Some(&t.seleccion), true)
            .await?;
        let origen = t.seleccion.origen.as_ref().ok_or(Error::Conflicto)?;
        if origen.version != m.version || origen.archivo != m.anterior {
            return Err(Error::Conflicto);
        }
        if let Some(n) = t.seleccion.cantidad_fotos_ia {
            return self.generar_fotos(t, m, n).await;
        }
        t.informe.avisos = validar_contexto(&m.contexto)?;
        self.avanzar(t, "disenando").await?;
        let fuentes = t.seleccion.diseno_de_ensayo();
        validar_fuentes(&fuentes)?;
        self.avanzar(t, "revisando").await?;
        let paquete = self
            .0
            .empaquetar(&actor, t.destino, &m, fuentes, &mut t.informe.avisos)
            .await?;
        let actor = self.0.actor(t.usuario).await?;
        let vigente = self
            .0
            .material(&actor, t.destino, Some(&t.seleccion), true)
            .await?;
        if vigente.contexto != m.contexto || vigente.version != m.version || vigente.anterior != m.anterior {
            return Err(Error::Conflicto);
        }
        self.avanzar(t, "exportando").await?;
        self.0.entregar(&actor, t.destino, t.id, m, paquete).await
    }

    /// Un intento por turno. Los mensajes del almacenamiento nunca se copian al informe público.
    pub async fn procesar(&self) -> Result<bool, ErrorAlmacen> {
        let Some(mut t) = self.0.tomar().await? else {
            return Ok(false);
        };
        // Si la entrega se confirmó antes de una caída, solo falta completar la cola.
        let resultado = if t.intento > 1
            && t.seleccion.cantidad_fotos_ia.is_none()
            && self.0.entregada(t.destino, t.id).await?
        {
            Ok(())
        } else if t.abandonos > 3 {
            Err(Error::Dato(
                "reserva",
                "El plazo de generación se agotó. Vuelve a intentarlo.",
            ))
        } else {
            self.generar(&mut t).await
        };
        let cambio = finalizar(&mut t.informe, resultado);
        self.0.registrar(&t, cambio).await?;
        Ok(true)
    }
}

/// El agotamiento de cupo conserva la conexión y el plazo, sin consumir un segundo intento de pago.
fn finalizar(informe: &mut Informe, resultado: Result<(), Error>) -> Cambio {
    match resultado {
        Ok(()) => {
            informe.etapa = "listo".into();
            Cambio::Terminado
        }
        Err(e) => {
            let motivo = match e {
                Error::SinCupo(hasta) => {
                    informe.etapa = "espera_cupo".into();
                    informe.avisos.push(
                        "Se agotó el cupo de diseño. El trabajo queda en espera sin usar otra conexión."
                            .into(),
                    );
                    return Cambio::Espera(hasta);
                }
                Error::Dato(_, motivo) => motivo,
                Error::NoExiste | Error::SinPermiso => "Ya no hay acceso a la campaña.",
                Error::Conflicto => "La campaña cambió mientras se generaba la página.",
                Error::Almacen(_) => "No se pudo completar la generación. Vuelve a intentarlo.",
            };
            informe.etapa = "fallo".into();
            informe.motivo = Some(motivo.into());
            Cambio::Fallido
        }
    }
}
