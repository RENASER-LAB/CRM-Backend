//! El publicador (023-R11 a R16, R19, P7-A, P12-A, P17-A): lo que hace el trabajador en cada vuelta. Suelta los arriendos vencidos
//! a `sin_confirmar`, verifica lo incierto, publica lo que toca (reclamo atómico, relectura con la empresa fijada, llamada a la red
//! SIN transacción abierta y registro del resultado en una transacción corta) y mide lo publicado. Con el modo `pausado` no toca
//! nada y la cola se conserva. Lo aprobado sale aunque quien lo aprobó ya no tenga el permiso (P17-A). Audita con `Autor::sistema`.
//! Lo lanza `apps/api` (`trabajador_salidas.rs`); las pruebas llaman a [`Publicador::publicar_siguiente`] a mano.

use super::acceso::{acotar, evento};
use crate::ports::outbound::{
    CanalDeSalida, ColaSalidas, DestinoReclamado, EstadoDeEmpresa, IntentoNuevo, LaminaPublica, LeerCanales,
    MedirEnRed, PiezaParaPublicar, PublicarEnRed, Registro, Reloj, ResultadoPublicacion,
    SolicitudPublicacion, VerificarEnRed,
};
use kernel::{Autor, ErrorAlmacen};
use publicaciones_domain::{
    DestinoParaSalir, Entrega, Estado, EstadoDestino, PiezaParaSalir, PoliticaDeReintento, validar_salida,
};
use serde_json::{Value, json};
use std::time::Duration;
use time::OffsetDateTime;

/// Si el trabajador publica (en el simulador) o está en pausa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModoPublicacion {
    Simulado,
    Pausado,
}

impl ModoPublicacion {
    /// Texto que va en cada intento.
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Simulado => "simulado",
            Self::Pausado => "pausado",
        }
    }
}

/// Cómo trabaja el publicador.
#[derive(Debug, Clone, Copy)]
pub struct ConfigPublicador {
    pub modo: ModoPublicacion,
    /// Cuánto se reserva un destino tomado; si vence, queda `sin_confirmar`.
    pub arriendo: Duration,
    pub politica: PoliticaDeReintento,
    /// Cuántos destinos publica como máximo por vuelta; y cuántos suelta, verifica y mide.
    pub por_vuelta: u16,
    /// Cuántos días se mide lo publicado (P12-A: 7).
    pub dias_de_medicion: i64,
}

/// Cuántos días se mide lo publicado (P12-A): cubre las marcas de 24 h y 7 días de n8n.
pub const DIAS_DE_MEDICION: i64 = 7;

/// Cuántos caracteres del comienzo del texto se buscan al verificar, como n8n.
const COMIENZO_PARA_VERIFICAR: usize = 60;

/// Lo que pasó con un pedido de publicar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoPublicar {
    /// No había nada listo para salir (o el modo es `pausado`).
    SinTrabajo,
    /// Se tomó un destino y quedó en ese estado.
    Hecho(EstadoDestino),
}

/// El publicador con sus puertos: la cola, la red (simulador), los canales, el estado de la empresa y el reloj.
pub struct Publicador<Q, N, C, E, R> {
    cola: Q,
    red: N,
    canales: C,
    empresas: E,
    reloj: R,
    config: ConfigPublicador,
}

/// Lo que se registra tras decidir el estado nuevo de un destino.
struct Salida {
    hacia: EstadoDestino,
    id_externo: Option<String>,
    enlace: Option<String>,
    detalle: Option<String>,
    error: Option<String>,
    siguiente: Option<OffsetDateTime>,
    descontar: bool,
    respuesta: Value,
}

impl Salida {
    /// Una salida que falla antes de llamar a la red, con su motivo legible.
    fn fallida(motivo: &str) -> Self {
        Self {
            hacia: EstadoDestino::Fallida,
            id_externo: None,
            enlace: None,
            detalle: None,
            error: Some(acotar(motivo)),
            siguiente: None,
            descontar: false,
            respuesta: json!({"resultado": "no_enviada"}),
        }
    }
}

impl<Q, N, C, E, R> Publicador<Q, N, C, E, R>
where
    Q: ColaSalidas,
    N: PublicarEnRed + VerificarEnRed + MedirEnRed,
    C: LeerCanales,
    E: EstadoDeEmpresa,
    R: Reloj,
{
    /// Arma el publicador.
    pub fn nuevo(cola: Q, red: N, canales: C, empresas: E, reloj: R, config: ConfigPublicador) -> Self {
        Self {
            cola,
            red,
            canales,
            empresas,
            reloj,
            config,
        }
    }

    /// Una vuelta entera del trabajador, cada paso acotado: soltar arriendos vencidos, verificar, publicar hasta `por_vuelta` y
    /// medir. En `pausado` no hace nada.
    pub async fn vuelta(&self) -> Result<(), ErrorAlmacen> {
        if self.config.modo == ModoPublicacion::Pausado {
            return Ok(());
        }
        self.soltar_vencidos().await?;
        self.verificar_pendientes().await?;
        for _ in 0..self.config.por_vuelta.max(1) {
            if self.publicar_siguiente().await? == ResultadoPublicar::SinTrabajo {
                break;
            }
        }
        self.medir_pendientes().await
    }

    /// Registra el paso de `desde` a `salida.hacia` con su intento (si lo hubo) y su auditoría de sistema.
    async fn registrar(
        &self,
        d: &DestinoReclamado,
        desde: EstadoDestino,
        salida: Salida,
        solicitud: Option<Value>,
    ) -> Result<bool, ErrorAlmacen> {
        let ahora = self.reloj.ahora();
        let auditoria = evento(
            d.empresa,
            Autor::sistema(),
            "publicar",
            "destino",
            d.destino.valor(),
            json!({"estado": desde.como_texto()}),
            json!({"estado": salida.hacia.como_texto(), "intentos": d.intentos}),
        );
        self.cola
            .registrar(Registro {
                empresa: d.empresa,
                destino: d.destino,
                version: d.version,
                desde,
                hacia: salida.hacia,
                ahora,
                id_externo: salida.id_externo,
                enlace: salida.enlace,
                detalle: salida.detalle,
                error: salida.error,
                siguiente_intento_en: salida.siguiente,
                descontar_intento: salida.descontar,
                intento: solicitud.map(|solicitud| IntentoNuevo {
                    modo: self.config.modo.como_texto(),
                    solicitud,
                    respuesta: salida.respuesta,
                }),
                auditoria,
            })
            .await
    }

    /// Los destinos que el servicio dejó a mitad (arriendo vencido) pasan a `sin_confirmar`: no se reenvían a ciegas (023-R12).
    pub async fn soltar_vencidos(&self) -> Result<(), ErrorAlmacen> {
        for d in self
            .cola
            .arriendos_vencidos(self.reloj.ahora(), self.config.por_vuelta)
            .await?
        {
            if let Ok(hacia) = EstadoDestino::Publicando.quedar_sin_confirmar() {
                let salida = Salida {
                    hacia,
                    error: None,
                    detalle: Some("Se cortó a mitad: se verifica en la red antes de reintentar.".into()),
                    ..Salida::fallida("")
                };
                self.registrar(&d, EstadoDestino::Publicando, salida, None)
                    .await?;
            }
        }
        Ok(())
    }

    /// Por qué no puede salir lo reclamado, antes de llamar a la red: la publicación ya no está aprobada, la empresa no está
    /// activa, el canal no sirve o la pieza pasa los límites de la red (023-R11, R17). `None`: puede salir.
    async fn por_que_no_sale(
        &self,
        d: &DestinoReclamado,
        pieza: Option<&PiezaParaPublicar>,
        canal: Option<&CanalDeSalida>,
    ) -> Result<Option<String>, ErrorAlmacen> {
        let Some(pieza) = pieza.filter(|p| p.estado == Estado::Aprobada) else {
            return Ok(Some("La publicación ya no está aprobada.".into()));
        };
        if self.empresas.esta_activa(d.empresa).await? != Some(true) {
            return Ok(Some("La empresa está suspendida.".into()));
        }
        let Some(canal) = canal else {
            return Ok(Some("La cuenta ya no existe.".into()));
        };
        let laminas: Vec<bool> = pieza.laminas.iter().map(Option::is_some).collect();
        let validar = PiezaParaSalir {
            formato: "",
            titulo: &pieza.titulo,
            texto: &pieza.texto,
            hashtags: 0,
            laminas_con_imagen: &laminas,
        };
        let destino = DestinoParaSalir {
            canal: canal.nombre.clone(),
            existe: true,
            red: canal.red,
            ubicacion: d.ubicacion,
            conectado: canal.conectado,
            de_la_marca: true,
            regla: None,
        };
        let ahora = self.reloj.ahora();
        Ok(validar_salida(&validar, &[destino], ahora, ahora)
            .err()
            .map(|faltas| {
                faltas
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            }))
    }

    /// La salida según lo que respondió la red (023-R16): publicada, fallida con su motivo legible, sin confirmar o reintento.
    fn tras_la_red(resultado: ResultadoPublicacion) -> Salida {
        let base = Salida::fallida("");
        let estado = |e: Entrega| {
            EstadoDestino::Publicando
                .tras_entrega(e)
                .unwrap_or(EstadoDestino::Fallida)
        };
        match resultado {
            ResultadoPublicacion::Publicada {
                id_externo,
                enlace,
                detalle,
            } => Salida {
                hacia: estado(Entrega::Publicada),
                respuesta: json!({"resultado": "publicada", "id_externo": id_externo}),
                id_externo: Some(acotar(&id_externo)),
                enlace: Some(acotar(&enlace)),
                detalle: detalle.as_deref().map(acotar),
                error: None,
                ..base
            },
            ResultadoPublicacion::Rechazada { motivo } => Salida {
                hacia: estado(Entrega::Rechazada),
                respuesta: json!({"resultado": "rechazada"}),
                error: Some(acotar(&motivo)),
                ..base
            },
            ResultadoPublicacion::Incierta { motivo } => Salida {
                hacia: estado(Entrega::Incierta),
                respuesta: json!({"resultado": "incierta"}),
                detalle: Some(acotar(&motivo)),
                error: None,
                ..base
            },
            ResultadoPublicacion::LimiteDeRed { vuelve_en } => Salida {
                hacia: estado(Entrega::Limite),
                respuesta: json!({"resultado": "limite", "vuelve_en": vuelve_en.unix_timestamp()}),
                siguiente: Some(vuelve_en),
                descontar: true,
                error: None,
                ..base
            },
        }
    }

    /// Toma un destino listo y lo publica: relee con la empresa fijada, comprueba que pueda salir, llama a la red sin transacción
    /// abierta y registra el resultado. Si el registro falla, el destino queda con su arriendo y, al vencer, `sin_confirmar`.
    pub async fn publicar_siguiente(&self) -> Result<ResultadoPublicar, ErrorAlmacen> {
        if self.config.modo == ModoPublicacion::Pausado {
            return Ok(ResultadoPublicar::SinTrabajo);
        }
        let Some(d) = self
            .cola
            .reclamar(self.reloj.ahora(), self.config.arriendo)
            .await?
        else {
            return Ok(ResultadoPublicar::SinTrabajo);
        };
        let pieza = self.cola.pieza(d.empresa, d.publicacion).await?;
        let canal = self.canales.canal(d.empresa, d.canal).await?;
        let (salida, solicitud) = match self.por_que_no_sale(&d, pieza.as_ref(), canal.as_ref()).await? {
            Some(motivo) => (
                Salida::fallida(&motivo),
                json!({"clave": d.destino.valor(), "enviada": false}),
            ),
            None => match (pieza, canal) {
                (Some(pieza), Some(canal)) => {
                    let solicitud = solicitud_de(&d, pieza, canal);
                    let resumen = resumen_de(&solicitud);
                    (Self::tras_la_red(self.red.publicar(&solicitud).await), resumen)
                }
                _ => (
                    Salida::fallida("La publicación ya no está aprobada."),
                    json!({"enviada": false}),
                ),
            },
        };
        let hacia = salida.hacia;
        if !self
            .registrar(&d, EstadoDestino::Publicando, salida, Some(solicitud))
            .await?
        {
            tracing::warn!(destino = %d.destino, "el destino cambió mientras se publicaba; no se registra el resultado");
        }
        Ok(ResultadoPublicar::Hecho(hacia))
    }

    /// Verifica lo `sin_confirmar` de más de la espera (P7-A): busca la clave del destino y el comienzo del texto,
    /// como n8n, y decide `publicada`, `reintento` (ya) o `fallida` al pasar el tope de intentos.
    pub async fn verificar_pendientes(&self) -> Result<(), ErrorAlmacen> {
        let ahora = self.reloj.ahora();
        let hasta = ahora - self.config.politica.espera_para_verificar();
        for d in self.cola.por_verificar(hasta, self.config.por_vuelta).await? {
            let pieza = self.cola.pieza(d.empresa, d.publicacion).await?;
            let canal = self.canales.canal(d.empresa, d.canal).await?;
            let hallazgo = match (pieza, canal.as_ref().and_then(|c| c.red.map(|r| (r, c)))) {
                (Some(p), Some((red, c))) => {
                    let comienzo: String = p.texto.chars().take(COMIENZO_PARA_VERIFICAR).collect();
                    self.red
                        .buscar_reciente(d.destino, red, &c.cuenta_externa, &comienzo)
                        .await
                }
                _ => None,
            };
            let Ok(hacia) =
                EstadoDestino::SinConfirmar.verificada(hallazgo.is_some(), d.intentos, &self.config.politica)
            else {
                continue;
            };
            let salida = Salida {
                hacia,
                error: (hacia == EstadoDestino::Fallida)
                    .then(|| format!("No apareció en la red tras {} intentos.", d.intentos)),
                siguiente: (hacia == EstadoDestino::Reintento).then_some(ahora),
                id_externo: hallazgo.as_ref().map(|h| acotar(&h.id_externo)),
                enlace: hallazgo.as_ref().map(|h| acotar(&h.enlace)),
                detalle: hallazgo
                    .is_some()
                    .then(|| "Confirmada al verificar en la red.".to_owned()),
                ..Salida::fallida("")
            };
            self.registrar(&d, EstadoDestino::SinConfirmar, salida, None)
                .await?;
        }
        Ok(())
    }

    /// Mide lo publicado en los últimos [`ConfigPublicador::dias_de_medicion`] días que no tiene la cifra de hoy (023-R19, P12-A).
    pub async fn medir_pendientes(&self) -> Result<(), ErrorAlmacen> {
        let ahora = self.reloj.ahora();
        let dia = ahora.date();
        let desde = ahora - time::Duration::days(self.config.dias_de_medicion);
        for d in self.cola.por_medir(dia, desde, self.config.por_vuelta).await? {
            let Some(canal) = self.canales.canal(d.empresa, d.canal).await? else {
                continue;
            };
            let Some(red) = canal.red else { continue };
            if let Some(m) = self
                .red
                .medir(red, &canal.cuenta_externa, &d.id_externo, dia)
                .await
            {
                self.cola.guardar_metricas(&d, dia, m).await?;
            }
        }
        Ok(())
    }
}

/// La solicitud a la red: la clave es el id del destino y las láminas, sus archivos en orden. Sin tokens.
fn solicitud_de(
    d: &DestinoReclamado,
    pieza: PiezaParaPublicar,
    canal: CanalDeSalida,
) -> SolicitudPublicacion {
    SolicitudPublicacion {
        clave_idempotencia: d.destino,
        red: canal.red.unwrap_or(publicaciones_domain::Plataforma::Instagram),
        ubicacion: d.ubicacion,
        cuenta_externa: canal.cuenta_externa,
        titulo: pieza.titulo,
        texto: pieza.texto,
        laminas: (1u16..)
            .zip(pieza.laminas)
            .filter_map(|(orden, a)| a.map(|archivo| LaminaPublica { orden, archivo }))
            .collect(),
    }
}

/// Lo que se guarda de la solicitud en `destino_intentos`: ids, red y largos, nunca el texto completo ni tokens (023-R21).
fn resumen_de(s: &SolicitudPublicacion) -> Value {
    json!({
        "clave": s.clave_idempotencia.valor(),
        "red": s.red.como_texto(),
        "ubicacion": s.ubicacion.como_texto(),
        "laminas": s.laminas.len(),
        "largo_texto": s.texto.chars().count(),
    })
}
