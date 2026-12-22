//! Composición del generador de ensayo mediante las API públicas de los módulos.
mod auditoria;
mod fotos;
mod kit;
mod paquete;
pub mod revision;
mod simulador;
mod trabajos;
mod videos;

pub use auditoria::LecturaAuditoriaGeneradorPg;

use anuncios_api::LeerPonentes;
use campanas_api::generacion::{Entrega, ParaGenerar};
use eventos_api::LeerSesiones;
use generador_application::{Archivo, Cambio, Destino, Error, Material, Puertos, Seleccion, Trabajo};
use ia_api::landings::{ColaPaginas, Pedido};
use kernel::{Actor, Autor, CampanaId, ErrorAlmacen, EventoAuditoria, UsuarioId};
use plataforma::bd::{error_almacen, transaccion_de};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::BTreeMap, sync::Arc};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use usuarios_api::ConsultaPersonas;
use uuid::Uuid;

pub const ESQUEMA: &str = "generador";

/// Solo la auditoría pertenece al generador.
pub fn migraciones() -> sqlx::migrate::Migrator {
    sqlx::migrate!("./migrations")
}

pub struct Servicios<C, A, E, I, U, V, M, F, G, R> {
    pub render: Option<revision::Render>,
    pub imagenes: Option<Arc<G>>,
    pub biblioteca: R,
    pub archivos: Option<Arc<F>>,
    pub ventas: Arc<V>,
    pub marcas: M,
    pub campanas: Arc<C>,
    pub anuncios: A,
    pub eventos: E,
    pub cola: I,
    pub usuarios: Arc<U>,
    pub pool: PgPool,
}

/// La consulta y el trabajador comparten los errores de acceso a campañas.
fn traducir(e: campanas_api::generacion::Error) -> Error {
    use campanas_api::generacion::Error as Falla;
    match e {
        Falla::SinPermiso => Error::SinPermiso,
        Falla::Conflicto => Error::Conflicto,
        Falla::NoExiste => Error::NoExiste,
        Falla::Incompleta => Error::Dato("landing", "Guarda la página de la campaña antes de generar."),
        Falla::Almacen(e) => Error::Almacen(e),
    }
}

/// La hora del evento conserva una zona explícita para que el kit pueda formatearla.
fn hora(t: OffsetDateTime) -> Result<String, Error> {
    t.format(&Rfc3339)
        .map_err(|_| Error::Dato("fecha_evento_id", "La hora no se puede mostrar."))
}

/// Anota solo la operación y la referencia, sin datos personales ni indicaciones.
async fn anotar(
    pool: &PgPool,
    actor: &Actor,
    d: Destino,
    id: Uuid,
    accion: &'static str,
) -> Result<(), ErrorAlmacen> {
    let mut tx = transaccion_de(pool, d.empresa).await?;
    let evento = EventoAuditoria::nuevo(d.empresa, Autor::equipo(actor), accion, "generacion").sobre(id);
    plataforma::auditoria::insertar(&mut tx, plataforma::sql_insertar_auditoria!("generador"), &evento)
        .await?;
    tx.commit().await.map_err(error_almacen)
}

impl<
    C: ParaGenerar,
    A: LeerPonentes + anuncios_api::LeerFotos + anuncios_api::medios::LeerMedios,
    F: archivos_api::LeerArchivo,
    G: archivos_api::GuardarArchivo,
    R: anuncios_api::IncorporarFoto,
    E: LeerSesiones,
    I: ColaPaginas,
    U: ConsultaPersonas,
    V: ventas_api::ConsultaVentas,
    M: empresas_api::ConsultaMarcas,
> Puertos for Servicios<C, A, E, I, U, V, M, F, G, R>
{
    /// Permite proponer preguntas antes de tener una página.
    async fn autorizar_propuesta(&self, actor: &Actor, d: Destino) -> Result<(), Error> {
        self.campanas
            .autorizar_propuesta(actor, d.empresa, CampanaId::desde(d.campana))
            .await
            .map_err(traducir)?;
        anotar(&self.pool, actor, d, d.campana, "proponer_cuestionario").await?;
        Ok(())
    }

    /// Las preguntas sugeridas no reciben identificadores hasta que el equipo las guarda.
    fn validar_propuesta(
        &self,
        preguntas: &[generador_application::cuestionario::Pregunta],
    ) -> Result<(), Error> {
        let propuesta = preguntas
            .iter()
            .map(|p| campanas_api::generacion::PedidoPregunta {
                id: None,
                paso: p.paso,
                orden: p.orden,
                etiqueta: p.etiqueta.clone(),
                tipo: p.tipo.into(),
                obligatoria: p.obligatoria,
                ayuda: None,
                palabra: None,
                opciones: p
                    .opciones
                    .iter()
                    .map(|o| (o.texto.clone(), o.descalifica, o.puntos))
                    .collect(),
            })
            .collect::<Vec<_>>();
        if !self.campanas.propuesta_valida(&propuesta) {
            return Err(Error::Dato(
                "preguntas",
                "La propuesta no cumple las reglas del cuestionario.",
            ));
        }
        Ok(())
    }

    /// El doble local entrega solo una imagen de prueba por llamada.
    async fn simular_foto(&self, t: &Trabajo, numero: u8) -> Result<Vec<u8>, Error> {
        simulador::foto(t, numero).await
    }

    /// Separa la escritura del tiempo que tarda el simulador.
    async fn guardar_foto(&self, t: &Trabajo, png: Vec<u8>) -> Result<Uuid, Error> {
        simulador::guardar(t, png, self.imagenes.as_deref()).await
    }

    /// El formato del simulador es PNG y solo se lee en la empresa de la sesión.
    async fn leer_foto(&self, d: Destino, archivo: Uuid) -> Result<Vec<u8>, Error> {
        self.archivos
            .as_deref()
            .ok_or(ErrorAlmacen::NoDisponible)?
            .leer(d.empresa, archivos_api::ArchivoId::desde(archivo))
            .await?
            .filter(|f| f.tipo_mime == "image/png")
            .map(|f| f.bytes)
            .ok_or(Error::NoExiste)
    }
    /// La biblioteca serializa aprobaciones y el generador identifica la acción en su auditoría.
    async fn incorporar_foto(
        &self,
        a: &Actor,
        t: &Trabajo,
        marca: kernel::MarcaId,
        archivo: Uuid,
    ) -> Result<Uuid, Error> {
        let ponente = *t.seleccion.ponentes.first().ok_or(Error::NoExiste)?;
        let foto = anuncios_api::FotoAprobada {
            marca,
            ponente,
            archivo,
            trabajo: t.id,
        };
        let id = self
            .biblioteca
            .incorporar(t.destino.empresa, &Autor::equipo(a), foto)
            .await?
            .ok_or(Error::NoExiste)?;
        anotar(&self.pool, a, t.destino, t.id, "aprobar_foto_ia").await?;
        Ok(id.valor())
    }
    /// Pide solo recursos vigentes de la marca en el orden exacto de selección.
    async fn material(
        &self,
        actor: &Actor,
        d: Destino,
        seleccion: Option<&Seleccion>,
        escritura: bool,
    ) -> Result<Material, Error> {
        let c = self
            .campanas
            .datos(actor, d.empresa, CampanaId::desde(d.campana), escritura)
            .await
            .map_err(traducir)?;
        let mut m = Material {
            marca: c.marca,
            version: c.version,
            anterior: c.anterior,
            contexto: serde_json::from_str(&c.contexto).map_err(trabajos::formato)?,
        };
        if let Some(ajustes) = c.ajustes {
            m.contexto["ajustes"] = serde_json::from_str(&ajustes).map_err(trabajos::formato)?;
        }
        let Some(s) = seleccion else { return Ok(m) };
        let marca = self
            .marcas
            .marca(d.empresa, c.marca)
            .await?
            .ok_or(Error::NoExiste)?;
        let producto = ventas_api::ProductoId::desde(c.producto);
        let p = self
            .ventas
            .productos_de_ids(d.empresa, &[producto])
            .await
            .map_err(|e| match e {
                ventas_api::ErrorVentasApi::Almacen(a) => Error::Almacen(a),
                _ => Error::NoExiste,
            })?
            .into_iter()
            .find(|v| v.id == producto && v.marca == marca.id)
            .ok_or(Error::NoExiste)?;
        m.contexto["marca"] = json!(marca.nombre);
        m.contexto["producto"] = json!(p.nombre);
        m.contexto["precio"] = json!(format!(
            "{} {}.{:02}",
            p.moneda,
            p.precio_centimos / 100,
            p.precio_centimos % 100
        ));
        let medios = self
            .anuncios
            .medios(d.empresa, c.marca, &s.videos, &s.ponentes)
            .await?;
        let ponentes = medios.ponentes;
        if ponentes.iter().map(|p| p.id).ne(s.ponentes.iter().copied()) {
            return Err(Error::Dato(
                "ponentes",
                "Elige ponentes de esta marca con permiso vigente.",
            ));
        }
        m.contexto["ponentes"] = Value::Array(
            ponentes
                .into_iter()
                .map(|p| json!({"id":p.id,"nombre":p.nombre,"texto":p.texto,"detalle":p.detalle,"fotos":[]}))
                .collect(),
        );
        if !s.fotos.is_empty() {
            let fotos = self.anuncios.fotos(d.empresa, c.marca, &s.fotos).await?;
            if fotos.iter().map(|f| f.id).ne(s.fotos.iter().copied())
                || (s.cantidad_fotos_ia.is_some() && fotos.iter().any(|f| f.ponente.is_none()))
                || fotos
                    .iter()
                    .any(|f| f.ponente.is_some_and(|p| !s.ponentes.contains(&p)))
            {
                return Err(Error::Dato(
                    "fotos",
                    "Elige fotos autorizadas de la marca o de los ponentes seleccionados.",
                ));
            }
            m.contexto["fotos"] = Value::Array(
                fotos
                    .into_iter()
                    .map(|f| {
                        json!({"src":format!("fotos/{}.webp",f.id),
                "alt":f.nombre,"archivo":f.archivo,"ponente":f.ponente})
                    })
                    .collect(),
            );
        }

        if medios
            .videos
            .iter()
            .map(|(id, _)| *id)
            .ne(s.videos.iter().copied())
        {
            return Err(Error::Dato(
                "videos",
                "Elige videos de la marca con archivo y permiso vigente.",
            ));
        }
        if s.referencias
            .iter()
            .any(|r| !medios.referencias.contains(&r.referencia))
        {
            return Err(Error::Dato(
                "referencias",
                "Elige una referencia autorizada de la marca.",
            ));
        }
        m.contexto["archivos_video"] = json!(medios.videos);
        m.contexto["catalogo"] = json!(medios.referencias);
        m.contexto["referencias"] = json!(s.referencias);
        let fechas = self
            .eventos
            .sesiones(d.empresa, c.producto, c.fecha_evento)
            .await?;
        if fechas.is_empty() && c.fecha_evento.is_some() {
            return Err(Error::Dato(
                "fecha_evento_id",
                "La fecha no corresponde al producto.",
            ));
        }
        let ahora = OffsetDateTime::now_utc();
        let mut sesiones = Vec::new();
        for f in fechas {
            if f.inicia_en <= ahora {
                return Err(Error::Dato("fecha_evento_id", "Elige una sesión futura."));
            }
            sesiones.push(
                json!({"id":f.id,"inicia_en":hora(f.inicia_en)?,"termina_en":f.termina_en.map(hora).transpose()?,
                "modalidad":f.modalidad,"lugar":f.lugar}),
            );
        }
        m.contexto["sesiones"] = Value::Array(sesiones);
        m.contexto["estilos"] = json!(s.estilos());
        kit::redaccion::aplicar(&mut m.contexto, &s.indicaciones, ahora.year())?;
        Ok(m)
    }

    /// El documento validado viaja entero por la API de campañas.
    async fn guardar_ajustes(
        &self,
        actor: &Actor,
        d: Destino,
        version: i32,
        ajustes: &generador_application::Ajustes,
    ) -> Result<(), Error> {
        let texto = serde_json::to_string(ajustes).map_err(trabajos::formato)?;
        self.campanas
            .guardar_ajustes(actor, d.empresa, CampanaId::desde(d.campana), version, &texto)
            .await
            .map_err(traducir)
    }

    /// Las membresías de la solicitud pueden haber cambiado mientras esperaba.
    async fn actor(&self, usuario: UsuarioId) -> Result<Actor, ErrorAlmacen> {
        Ok(Actor {
            usuario: Some(usuario),
            admin_plataforma: false,
            membresias: self.usuarios.membresias(usuario).await?,
        })
    }

    /// La campaña y la persona de la sesión nunca se toman del cuerpo.
    async fn encolar(
        &self,
        actor: &Actor,
        d: Destino,
        clave: Uuid,
        seleccion: &Seleccion,
    ) -> Result<Uuid, Error> {
        let id = self
            .cola
            .pedir(Pedido {
                imagen: seleccion.cantidad_fotos_ia.is_some(),
                empresa: d.empresa,
                campana: d.campana,
                usuario: actor.usuario.ok_or(Error::SinPermiso)?.valor(),
                clave,
                entrada: serde_json::to_string(seleccion).map_err(trabajos::formato)?,
            })
            .await?;
        anotar(&self.pool, actor, d, id, "pedir").await?;
        Ok(id)
    }

    /// Busca en la cola por los tres identificadores.
    async fn ver(&self, d: Destino, id: Uuid) -> Result<Trabajo, Error> {
        Ok(trabajos::trabajo(
            self.cola
                .ver(d.empresa, d.campana, id)
                .await?
                .ok_or(Error::NoExiste)?,
        )?)
    }

    /// La búsqueda solo devuelve el pedido iniciado por esa persona.
    async fn recuperar(
        &self,
        usuario: UsuarioId,
        d: Destino,
        clave: Uuid,
        imagen: bool,
    ) -> Result<Trabajo, Error> {
        let fila = self
            .cola
            .recuperar(d.empresa, d.campana, usuario.valor(), clave, imagen)
            .await?
            .ok_or(Error::NoExiste)?;
        Ok(trabajos::trabajo(fila)?)
    }

    /// La cancelación queda registrada con el usuario efectivo.
    async fn cancelar(&self, actor: &Actor, d: Destino, id: Uuid) -> Result<(), Error> {
        if !self.cola.cancelar(d.empresa, d.campana, id).await? {
            return Err(Error::Conflicto);
        }
        Ok(anotar(&self.pool, actor, d, id, "cancelar").await?)
    }

    /// Mantiene la reserva asignada por el módulo de IA.
    async fn tomar(&self) -> Result<Option<Trabajo>, ErrorAlmacen> {
        self.cola.tomar().await?.map(trabajos::trabajo).transpose()
    }

    /// La cola condiciona cada cambio a la reserva.
    async fn registrar(&self, t: &Trabajo, c: Cambio) -> Result<bool, ErrorAlmacen> {
        trabajos::registrar(&self.cola, t, c).await
    }

    /// Componer HTML y generar el ZIP son operaciones de CPU.
    async fn empaquetar(
        &self,
        actor: &Actor,
        destino: Destino,
        material: &Material,
        fuentes: BTreeMap<String, String>,
        avisos: &mut Vec<String>,
    ) -> Result<Vec<u8>, Error> {
        let empresa = destino.empresa;
        let render = self.render.as_ref().ok_or(revision::SIN_MEDIDAS)?;
        let mut contexto = material.contexto.clone();
        let mut medios = tokio::time::timeout(
            std::time::Duration::from_secs(75),
            fotos::preparar(&mut contexto, empresa, self.archivos.as_deref()),
        )
        .await
        .map_err(|_| Error::Dato("fotos", "Se agotó el tiempo de preparación de las fotos."))??;
        kit::redaccion::organizar_fotos(&mut contexto)?;
        medios.extend(videos::preparar(&mut contexto, empresa, self.archivos.as_deref(), avisos).await?);
        let ensayo = revision::Ensayo {
            render,
            servidor: self.campanas.as_ref(),
            destino,
            contexto: &contexto,
            medios: &medios,
        };
        tokio::time::timeout(
            std::time::Duration::from_secs(180),
            ensayo.revisar(actor, fuentes, avisos),
        )
        .await
        .map_err(|_| revision::SIN_MEDIDAS)?
    }

    /// Recupera la constancia de una entrega que ya confirmó campañas.
    async fn entregada(&self, d: Destino, trabajo: Uuid) -> Result<bool, ErrorAlmacen> {
        self.campanas
            .entregada(d.empresa, CampanaId::desde(d.campana), trabajo)
            .await
    }

    /// El control de versión de campañas evita sustituir ediciones concurrentes.
    async fn entregar(
        &self,
        actor: &Actor,
        d: Destino,
        trabajo: Uuid,
        m: Material,
        paquete: Vec<u8>,
    ) -> Result<(), Error> {
        self.campanas
            .guardar(
                actor,
                d.empresa,
                CampanaId::desde(d.campana),
                Entrega {
                    trabajo,
                    version: m.version,
                    anterior: m.anterior,
                    contexto: m.contexto.to_string(),
                    paquete,
                },
            )
            .await
            .map_err(traducir)
    }

    /// En la vista previa solo se permiten la portada y el agradecimiento del ZIP vigente.
    async fn descargar(&self, actor: &Actor, d: Destino, archivo: Archivo) -> Result<Vec<u8>, Error> {
        let zip = self
            .campanas
            .descargar(actor, d.empresa, CampanaId::desde(d.campana))
            .await
            .map_err(traducir)?;
        paquete::extraer(zip, archivo)
    }
}
