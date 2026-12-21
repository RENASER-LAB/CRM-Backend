//! Datos de la revisión de una subida. Las posiciones corresponden a los controles del formulario original.
use crate::{
    ArchivosDePagina, ErrorArchivo, ErrorDeCampanas, LeerProductos, TipoPregunta, VistaCampana, VistaLanding,
};
use campanas_domain::revision::{Hallazgo, fechas, hallazgo};
use kernel::{EmpresaId, ErrorAlmacen};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future};
use time::OffsetDateTime;
use uuid::Uuid;

pub type Agendas = BTreeMap<Uuid, Agenda>;
pub type Agenda = Vec<(Uuid, OffsetDateTime)>;
pub type Mapeo = BTreeMap<String, Uuid>;
pub struct Campo {
    pub indice: usize,
    pub grupo: Option<&'static str>,
    pub nombre: String,
    pub tipo: String,
    pub opciones: Vec<String>,
}

pub struct Inspeccion {
    pub texto: String,
    pub campos: Vec<Campo>,
    pub formulario: Option<usize>,
    pub observaciones: Vec<Hallazgo>,
}

pub trait AnalizarSubidas: ArchivosDePagina {
    /// Analiza fuera de la transacción y solo consulta al juez al lanzar una ronda.
    fn analizar(
        &self,
        empresa: EmpresaId,
        bytes: Vec<u8>,
        tipo: String,
        juzgar: bool,
    ) -> impl Future<Output = Result<Inspeccion, ErrorArchivo>> + Send;
    /// Inserta la configuración congelada en la aprobación. Solo las rutas públicas admitidas pueden pedir recursos.
    fn montar(
        &self,
        bytes: Vec<u8>,
        tipo: String,
        montaje: Value,
        ruta: String,
        dominio: bool,
    ) -> impl Future<Output = Result<Option<(Vec<u8>, String)>, ErrorArchivo>> + Send;
}

/// Las campañas de fecha fija también pueden ofrecer otros días del mismo evento.
pub(crate) async fn cargar_agenda(
    p: &impl LeerProductos,
    e: EmpresaId,
    c: &VistaCampana,
    l: &mut VistaLanding,
) -> Result<(), ErrorAlmacen> {
    if l.origen.as_deref() == Some("subida") {
        l.agenda = p.agenda(e, c.producto).await?;
    }
    Ok(())
}

/// Descarta un archivo ausente antes de analizarlo. Ningún identificador proviene de la URL del navegador.
pub(crate) async fn inspeccionar(
    f: &impl AnalizarSubidas,
    e: EmpresaId,
    l: &VistaLanding,
    juzgar: bool,
) -> Result<Inspeccion, ErrorDeCampanas> {
    let id = l.archivo.ok_or(ErrorDeCampanas::NoExiste)?;
    let (bytes, tipo) = f.leer(e, id).await?.ok_or(ErrorDeCampanas::NoExiste)?;
    Ok(f.analizar(e, bytes, tipo, juzgar).await?)
}

/// Sistema de correspondencias por id de pregunta, nombre del campo o tipo del contacto.
fn corresponde(campo: &Campo, q: &crate::Pregunta) -> bool {
    if matches!(
        q.tipo,
        TipoPregunta::Nombre | TipoPregunta::Whatsapp | TipoPregunta::Sesion
    ) {
        return campo.tipo == q.tipo.como_texto();
    }
    campo.nombre == q.id.valor().to_string()
        || campo.nombre.eq_ignore_ascii_case(q.etiqueta.trim())
        || campo.tipo == q.tipo.como_texto()
}

impl Inspeccion {
    /// El selector y las opciones se resuelven desde el mismo formulario que envía el contacto.
    pub fn opciones(&self) -> Vec<String> {
        self.campos
            .iter()
            .find(|c| c.tipo == "sesion")
            .map(|f| f.opciones.clone())
            .unwrap_or_default()
    }

    /// La falta de teléfono o nombre no puede descartarse. Una opción ambigua tampoco se puede montar.
    pub(crate) fn revisar(mut self, c: &VistaCampana, l: &VistaLanding) -> Vec<Hallazgo> {
        let dias = l.agenda.iter().map(|(id, t)| (*id, t.date())).collect::<Vec<_>>();
        let mut h = fechas(&self.texto, &dias, c.fecha_evento);
        if self.formulario.is_none() {
            h.push(hallazgo(
                "formulario",
                true,
                "",
                "Usa un único formulario con nombre y teléfono.",
            ));
        }
        for q in l.preguntas.iter().filter(|q| !q.retirada) {
            if !self.campos.iter().any(|f| corresponde(f, q)) {
                h.push(hallazgo(
                    "campo",
                    q.obligatoria || q.tipo == TipoPregunta::Sesion,
                    &q.etiqueta,
                    "Vincula esta pregunta a un campo del formulario.",
                ));
            }
        }
        if self.campos.iter().any(|f| f.tipo == "sesion")
            && !l
                .preguntas
                .iter()
                .any(|q| !q.retirada && q.tipo == TipoPregunta::Sesion)
        {
            h.push(hallazgo(
                "campo",
                true,
                "sesion",
                "Añade la pregunta de sesión al cuestionario.",
            ));
        }
        h.append(&mut self.observaciones);
        h
    }

    /// Cierra el mapa con las opciones reales y la agenda del producto. Los datos de la versión aprobada son inmutables.
    pub(crate) fn montaje(
        &self,
        c: &VistaCampana,
        l: &VistaLanding,
        mapa: &Mapeo,
    ) -> Result<Value, ErrorDeCampanas> {
        let error = |m: &str| ErrorDeCampanas::Aprobacion(m.into());
        let form = self
            .formulario
            .ok_or_else(|| error("Falta un formulario con nombre y teléfono."))?;
        let consentimiento = l
            .datos
            .consentimiento
            .as_ref()
            .ok_or_else(|| error("Declara la casilla de consentimiento."))?;
        let opciones = self.opciones();
        let unicas = opciones.iter().collect::<std::collections::BTreeSet<_>>();
        let selectores = self.campos.iter().filter(|f| f.tipo == "sesion").count();
        if selectores > 1
            || (selectores == 1 && opciones.is_empty())
            || opciones.len() != mapa.len()
            || opciones.iter().any(|o| {
                !mapa
                    .get(o)
                    .is_some_and(|id| l.agenda.iter().any(|(i, _)| i == id))
            })
            || unicas.len() != opciones.len()
        {
            return Err(error(
                "Asigna todas las opciones del selector a fechas vigentes del evento.",
            ));
        }
        let mut campos = Vec::new();
        let mut sesion = None;
        for q in l.preguntas.iter().filter(|q| !q.retirada) {
            if let Some(f) = self.campos.iter().find(|f| corresponde(f, q)) {
                if q.tipo == TipoPregunta::Sesion {
                    if sesion.is_some() || f.tipo != "sesion" {
                        return Err(error("Revisa la pregunta de sesión."));
                    }
                    sesion = Some(q.id.valor());
                }
                // Los índices excluyen campos ocultos y distinguen las casillas de otros controles del mismo nombre.
                let indices = if f.grupo.is_some() && !f.nombre.is_empty() {
                    self.campos
                        .iter()
                        .filter(|c| c.nombre == f.nombre && c.grupo == f.grupo)
                        .map(|c| c.indice)
                        .collect()
                } else {
                    vec![f.indice]
                };
                let opciones = q
                    .opciones
                    .iter()
                    .map(|o| json!({"texto":o.texto,"puntos":o.puntos,"descalifica":o.descalifica}))
                    .collect::<Vec<_>>();
                campos.push(
                    json!({"id":q.id.valor(),"indice":f.indice,"indices":indices,"paso":q.paso,"tipo":q.tipo.como_texto(),"opciones":opciones}),
                );
            } else if q.obligatoria
                || matches!(
                    q.tipo,
                    TipoPregunta::Nombre | TipoPregunta::Whatsapp | TipoPregunta::Sesion
                )
            {
                return Err(error("Falta un campo del cuestionario obligatorio."));
            }
        }
        if sesion.is_some() != (selectores == 1) {
            return Err(error("Vincula el selector de fecha a una pregunta de sesión."));
        }
        // Una sesión reprogramada conserva el id pero ya no corresponde al horario confirmado.
        let elegidas = mapa.values().collect::<std::collections::BTreeSet<_>>();
        let horarios = l
            .agenda
            .iter()
            .filter(|(id, _)| elegidas.contains(id))
            .map(|(id, t)| (id.to_string(), t.unix_timestamp_nanos().to_string()))
            .collect::<BTreeMap<_, _>>();
        let mut visibles = BTreeMap::new();
        for (valor, id) in mapa {
            let fecha = l
                .agenda
                .iter()
                .find(|(i, _)| i == id)
                .ok_or_else(|| error("Se retiró la sesión."))?
                .1;
            let iso = fecha
                .format(&time::format_description::well_known::Rfc3339)
                .map_err(|_| error("Revisa el horario de la sesión."))?;
            visibles.insert(valor, iso);
        }
        Ok(
            json!({"version":1,"fechas":visibles,"horarios":horarios,"codigo":c.codigo,"producto":c.producto,"formulario":form,"campos":campos,
            "filtro":l.datos.registro==crate::Registro::Cuestionario && l.datos.filtro,"minimo":l.datos.puntaje_minimo,
            "sesion":sesion,"mapeo":mapa,"consentimiento":{"texto":consentimiento.texto(),"version":consentimiento.version()}}),
        )
    }
}

/// La versión y la ronda observadas protegen incluso al volver a revisar los mismos bytes.
pub struct Ronda {
    pub version: i32,
    pub anterior: Option<OffsetDateTime>,
    pub hallazgos: Vec<Hallazgo>,
}

pub struct Descarte {
    pub id: Uuid,
    pub version: i32,
    pub archivo: Uuid,
    pub ronda: OffsetDateTime,
    pub usuario: kernel::UsuarioId,
    pub motivo: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aprobacion {
    pub version: i32,
    pub ronda: OffsetDateTime,
    pub huella: String,
    pub datos: Value,
}

/// Las dos rutas de aprobación aplican los mismos controles antes de acreditar el paso cinco.
pub(crate) async fn preparar(
    f: &impl AnalizarSubidas,
    productos: &impl LeerProductos,
    e: EmpresaId,
    c: &VistaCampana,
    l: &VistaLanding,
    mapa: &Mapeo,
) -> Result<Aprobacion, ErrorDeCampanas> {
    let huella = crate::use_cases::vista::huella_actual(c, l);
    let mut motivos = vec![];
    if !matches!(
        l.revision_estado.as_deref(),
        Some("sin_hallazgos" | "con_hallazgos")
    ) || l.revision_huella.as_ref() != Some(&huella)
    {
        motivos.push("Revisa de nuevo la página y la agenda.");
    }
    if l.bloqueantes_abiertos {
        motivos.push("Resuelve los hallazgos bloqueantes.");
    }
    if c.fecha_evento
        .is_some_and(|id| !l.agenda.iter().any(|(i, _)| *i == id))
    {
        motivos.push("La fecha fija no está vigente.");
    }
    if !motivos.is_empty() {
        return Err(ErrorDeCampanas::Aprobacion(motivos.join(" ")));
    }
    let ronda = l.revisada_en.ok_or(ErrorDeCampanas::Version)?;
    let datos = confirmar(
        &l.agenda,
        async { inspeccionar(f, e, l, false).await?.montaje(c, l, mapa) },
        productos.agenda(e, c.producto),
        || {
            ErrorDeCampanas::Aprobacion(
                "Cambió la agenda durante la aprobación. Revisa la página de nuevo.".into(),
            )
        },
    )
    .await?;
    Ok(Aprobacion {
        version: c.version,
        ronda,
        huella,
        datos,
    })
}

/// Sin selector decide la campaña. Solo se permite omitir una selección en un envío parcial.
pub(crate) fn fecha_elegida(
    m: &Value,
    envio: &campanas_api::EnvioDeRespuestas,
) -> Result<Option<Uuid>, campanas_api::ErrorEvaluacion> {
    let invalida = || campanas_api::ErrorEvaluacion::DatoInvalido {
        campo: "respuestas",
        motivo: "Elige una sesión de esta página.".into(),
    };
    let Some((_, valores)) = envio
        .respuestas
        .iter()
        .find(|(id, _)| m["sesion"] == id.to_string())
    else {
        return if envio.completo { Err(invalida()) } else { Ok(None) };
    };
    let [opcion] = valores.as_slice() else {
        return Err(invalida());
    };
    m["mapeo"]
        .get(opcion)
        .and_then(Value::as_str)
        .and_then(|v| Uuid::parse_str(v).ok())
        .map(Some)
        .ok_or_else(invalida)
}

/// Resultados de una ronda y datos visibles con permiso de lectura de la campaña.
pub struct Informe {
    pub estado: Option<String>,
    pub al_dia: bool,
    pub hallazgos: Vec<Value>,
    pub opciones: Vec<String>,
    pub fechas: Agenda,
}

/// Espera a que termine el análisis antes de iniciar la segunda lectura, fuera del candado de escritura.
pub(crate) async fn confirmar<T>(
    antes: &Agenda,
    analisis: impl Future<Output = Result<T, ErrorDeCampanas>>,
    agenda: impl Future<Output = Result<Agenda, ErrorAlmacen>>,
    conflicto: impl FnOnce() -> ErrorDeCampanas,
) -> Result<T, ErrorDeCampanas> {
    let datos = analisis.await?;
    if *antes != agenda.await? {
        return Err(conflicto());
    }
    Ok(datos)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Mismo id, nuevo horario entre la lectura inicial y el final del montaje.
    #[tokio::test]
    async fn una_reprogramacion_durante_el_analisis_no_se_aprueba() {
        let id = Uuid::now_v7();
        let t = OffsetDateTime::UNIX_EPOCH;
        let antes = vec![(id, t)];
        let hora = std::cell::Cell::new(t);
        let resultado = confirmar(
            &antes,
            async {
                hora.set(t + time::Duration::days(1));
                Ok(json!({}))
            },
            async { Ok(vec![(id, hora.get())]) },
            || ErrorDeCampanas::Aprobacion("Cambió la agenda.".into()),
        )
        .await;
        assert!(matches!(resultado, Err(ErrorDeCampanas::Aprobacion(_))));
    }
}
