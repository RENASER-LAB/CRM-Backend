//! La investigación del carrusel (WF-05 de n8n): la búsqueda en la biblioteca es del sistema, el modelo solo elige la idea
//! y copia el fragmento, y el código comprueba que la cita está de verdad en la fuente. Un fragmento que no se encuentra no
//! frena el trabajo (como en n8n): queda como aviso para quien aprueba. Si la biblioteca no trae nada, no se llama al
//! modelo: la investigación queda vacía y el carrusel se redacta solo con tema y brief (spec 012, decisión 25). Usa el
//! puerto `BuscarFuentes` (la biblioteca, T7), la sesión de modelos y `verificar_fragmento` del dominio; lo llama `carrusel`.

use super::borrador::FuenteUsada;
use super::entrada::EntradaTrabajo;
use super::error::ErrorProducir;
use super::salidas::SalidaFuente;
use super::sesion::Sesion;
use crate::ports::outbound::{BuscarFuentes, ClavePrompt, Modelos, Prompts, Reloj};
use kernel::UsuarioId;
use publicaciones_domain::{Aviso, Candidata, verificar_fragmento};
use serde_json::json;

/// Lo que el redactor recibe de la investigación. Vacía y con `sin_fuentes` si la biblioteca no devolvió nada.
#[derive(Default)]
pub(super) struct Investigacion {
    pub idea: String,
    pub por_que: String,
    pub fragmento: String,
    pub fuente_id: String,
    pub titulo_fuente: String,
    pub verificada: bool,
    /// El pasaje de la biblioteca que contiene la cita verificada (para marcarlo como usado al entregar).
    pub usada: Option<FuenteUsada>,
    /// Los pasajes de la misma fuente que la búsqueda devolvió, literales; contra ellos se compara la cita del redactor.
    pub literales: Vec<String>,
    pub angulos: Vec<String>,
    pub cobertura: String,
    pub fase_del_curso: String,
    /// La biblioteca no trajo fuentes: no hubo investigación, ni cita que verificar, ni fuente que marcar como usada.
    pub sin_fuentes: bool,
}

impl Investigacion {
    /// Los pasajes literales como `&str`, como los pide el dominio.
    pub fn literales_ref(&self) -> Vec<&str> {
        self.literales.iter().map(String::as_str).collect()
    }

    /// La investigación de cuando la biblioteca no trae fuentes: todo vacío, sin nada que citar.
    fn sin_fuentes() -> Self {
        Self {
            sin_fuentes: true,
            ..Self::default()
        }
    }

    /// El aviso de que no hubo fuente en la biblioteca o de que la cita no se pudo verificar, si es el caso.
    pub fn aviso(&self) -> Option<Aviso> {
        if self.sin_fuentes {
            return Some(Aviso::SinFuenteDeBiblioteca);
        }
        (!self.verificada).then_some(Aviso::FragmentoSinVerificar)
    }
}

/// Busca los fragmentos, deja que el modelo elija y comprueba la cita. Si la biblioteca no devuelve nada, no llama al
/// modelo y devuelve la investigación vacía ([`Investigacion::sin_fuentes`]).
pub(super) async fn investigar<M: Modelos, P: Prompts, R: Reloj, B: BuscarFuentes>(
    s: &mut Sesion<'_, M, P, R>,
    fuentes: &B,
    entrada: &EntradaTrabajo,
) -> Result<Investigacion, ErrorProducir> {
    let encontradas = fuentes
        .buscar(
            s.empresa,
            UsuarioId::desde(entrada.solicitado_por),
            s.marca.id,
            &entrada.tema,
            entrada.brief.as_deref(),
        )
        .await?;
    if encontradas.is_empty() {
        return Ok(Investigacion::sin_fuentes());
    }
    let encargo = json!({
        "cuenta": s.marca.nombre_corto,
        "nombre_cuenta": s.marca.nombre,
        "tema": entrada.tema,
        "brief": entrada.brief,
        "fragmentos": encontradas.iter().map(|f| json!({
            "source_id": f.fuente_id, "titulo": f.titulo, "tematica": f.tematica,
            "enlace": f.enlace, "texto": f.contenido,
        })).collect::<Vec<_>>(),
    });
    let elegida: SalidaFuente = s
        .redactar(
            ClavePrompt::FuenteDeInvestigacion,
            "investigar",
            "investigacion",
            encargo,
            |f: &SalidaFuente| {
                if f.fragment.trim().is_empty() {
                    Err("el fragmento viene vacío".into())
                } else {
                    Ok(())
                }
            },
        )
        .await?;
    let candidatas: Vec<Candidata> = encontradas
        .iter()
        .map(|f| Candidata {
            fuente_id: f.fuente_id.clone(),
            contenido: f.contenido.clone(),
        })
        .collect();
    let cita = verificar_fragmento(&elegida.source_id, &elegida.fragment, &candidatas);
    let usada = cita
        .verificada
        .then(|| {
            encontradas.iter().find(|f| {
                f.fuente_id == cita.fuente_id
                    && verificar_fragmento(
                        &f.fuente_id,
                        &elegida.fragment,
                        &[Candidata {
                            fuente_id: f.fuente_id.clone(),
                            contenido: f.contenido.clone(),
                        }],
                    )
                    .verificada
            })
        })
        .flatten()
        .map(|f| FuenteUsada {
            fuente_id: f.fuente_id.clone(),
            fragmento: f.fragmento,
        });
    let mismos = encontradas.iter().filter(|f| f.fuente_id == cita.fuente_id);
    let mut literales: Vec<String> = Vec::new();
    if cita.verificada {
        literales.push(elegida.fragment.clone());
    }
    literales.extend(mismos.clone().map(|f| f.contenido.clone()));
    Ok(Investigacion {
        idea: elegida.idea,
        por_que: elegida.why,
        fragmento: elegida.fragment,
        titulo_fuente: mismos.map(|f| f.titulo.clone()).next().unwrap_or_default(),
        fuente_id: cita.fuente_id,
        verificada: cita.verificada,
        usada,
        literales,
        angulos: elegida.angles,
        cobertura: elegida.coverage,
        fase_del_curso: elegida.course_phase,
        sin_fuentes: false,
    })
}
