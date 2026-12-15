//! El flyer (WF-07F y WF-06F de n8n): los datos críticos los pone el sistema desde el evento, el modelo solo redacta los
//! textos de apoyo, y el código compara lo que el juez lee en cada lámina contra esos datos (el veredicto del modelo no
//! manda). Dos láminas por publicación: la 1 en 4:5 (feed) y la 2 en 9:16 (historia), decisión del dueño. Con plantilla
//! de `render` las dibuja el servicio; si no, la IA, con un reintento que edita la imagen anterior. Usa `borrador`,
//! `sesion` y las reglas `juzgar_flyer` y `estrategia_de_reintento` del dominio; lo llama `productor`.

use super::avisos::{de_calidad, de_render, juntar};
use super::borrador::{Borrador, LaminaLista, TextoDelModelo, armar_texto};
use super::entrada::{DatosEvento, EntradaTrabajo};
use super::error::ErrorProducir;
use super::plantilla::rellenar;
use super::salidas::{PublicacionFlyer, SalidaFlyer, SalidaQaFlyer};
use super::sesion::{ALTO_FEED, ALTO_HISTORIA, ANCHO, Sesion};
use crate::ports::outbound::{
    AspectoFlyer, AvisoDePublicacion, ClavePrompt, DatoFlyer, ErrorRender, LaminaFlyer, Modelos, PedidoFlyer,
    Prompts, Reloj, Render,
};
use publicaciones_domain::{
    Aviso, CampoCritico, DatosCriticos, EstrategiaDeReintento, EventoFlyer, Formato, InformeQaFlyer, Lectura,
    Proporcion, ReglaLaminas, ReglaRed, avisar_promesa_prohibida, avisar_textos_largos, debe_reintentar,
    estrategia_de_reintento, instruccion_de_reintento, juzgar_flyer, limpiar_instruccion_del_juez,
    normalizar_hashtags, normalizar_vinetas,
};
use serde_json::{Value, json};

/// Las dos láminas del flyer, en su orden: el feed y la historia.
const ASPECTOS: [AspectoFlyer; 2] = [AspectoFlyer::Feed4x5, AspectoFlyer::Historia9x16];
/// Cómo se nombra cada lámina cuando no hay evento que lo diga.
const TITULOS: [&str; 2] = ["Feed 4:5", "Historia 9:16"];
/// Cómo se nombra el tipo de evento cuando el equipo no lo dice.
const TIPO_POR_DEFECTO: &str = "evento";

/// Lo que el flyer necesita además de la sesión.
pub(super) struct Pedido<'a> {
    pub entrada: &'a EntradaTrabajo,
    pub regla_red: &'a ReglaRed,
}

/// El evento del pedido como lo lee el dominio.
fn evento_del_dominio(e: &DatosEvento) -> EventoFlyer<'_> {
    EventoFlyer {
        titulo: Some(&e.titulo),
        fecha: e.fecha.as_deref(),
        hora: e.hora.as_deref(),
        lugar: e.lugar.as_deref(),
        precio: e.precio.as_deref(),
        ponente: e.ponente.as_deref(),
        inscripcion: e.inscripcion.as_deref(),
    }
}

/// El encargo del redactor: la marca, el evento y los topes de la red. La inscripción va como dato del evento porque el
/// agente no pone enlaces propios.
fn encargo(s: &Sesion<'_, impl Modelos, impl Prompts, impl Reloj>, p: &Pedido<'_>, e: &DatosEvento) -> Value {
    json!({
        "cuenta": s.marca.nombre_corto,
        "nombre_cuenta": s.marca.nombre,
        "evento": {
            "tipo": e.tipo.as_deref().unwrap_or(TIPO_POR_DEFECTO), "titulo": e.titulo, "fecha": e.fecha,
            "hora": e.hora, "lugar": e.lugar, "precio": e.precio, "ponente": e.ponente,
            "inscripcion": e.inscripcion, "descripcion": e.descripcion,
        },
        "destino": "sin destino propio: la inscripción va como dato del evento",
        "brief": p.entrada.brief,
        "plataformas": [p.entrada.plataforma],
        "cantidad": 1,
        "hashtag_de_la_marca": s.marca.hashtag,
        "tope_de_hashtags": p.regla_red.max_hashtags(),
        "tope_de_caracteres_del_caption": p.regla_red.max_caracteres(),
    })
}

/// El bloque de texto del flyer: los textos del modelo y los datos críticos tal cual (`text_block` de `flyer_visual`).
fn bloque_de_texto(pb: &PublicacionFlyer, vinetas: &[String], datos: &DatosCriticos) -> String {
    let mut lineas: Vec<String> = Vec::new();
    if !pb.kicker.trim().is_empty() {
        lineas.push(format!("- Gancho: \"{}\"", pb.kicker.trim()));
    }
    for d in datos.iter() {
        lineas.push(format!("- {}: \"{}\"", d.campo.etiqueta(), d.valor));
    }
    if !pb.subtitle.trim().is_empty() {
        lineas.push(format!("- Subtítulo: \"{}\"", pb.subtitle.trim()));
    }
    lineas.extend(vinetas.iter().map(|v| format!("- Punto: \"{v}\"")));
    if !pb.cta_text.trim().is_empty() {
        lineas.push(format!("- Botón: \"{}\"", pb.cta_text.trim()));
    }
    lineas.join("\n")
}

/// Lo que el juez debe comparar (`<esperado>` de `flyer_qa`): cada dato crítico en su orden y los textos de apoyo.
fn esperado(
    pb: &PublicacionFlyer,
    vinetas: &[String],
    datos: &DatosCriticos,
    aspecto: AspectoFlyer,
    paleta: &str,
) -> Value {
    json!({
        "formato": etiqueta_de(aspecto),
        "datos_criticos": datos.iter().map(|d| json!({ "field": d.campo.etiqueta(), "value": d.valor })).collect::<Vec<_>>(),
        "gancho": pb.kicker, "subtitulo": pb.subtitle, "puntos": vinetas, "llamado_a_la_accion": pb.cta_text,
        "paleta": paleta, "persona_esperada": false,
    })
}

/// El nombre de la medida para los prompts.
fn etiqueta_de(aspecto: AspectoFlyer) -> &'static str {
    match aspecto {
        AspectoFlyer::Feed4x5 => "feed 4:5 (1080x1350)",
        AspectoFlyer::Historia9x16 => "historia 9:16 (1080x1920)",
    }
}

/// El informe del juez del flyer en el tipo del dominio: cada dato leído, con su nombre.
fn informe_del_dominio(s: Option<SalidaQaFlyer>) -> InformeQaFlyer {
    let Some(s) = s else {
        return InformeQaFlyer {
            fallo_del_juez: true,
            ..InformeQaFlyer::default()
        };
    };
    InformeQaFlyer {
        pasa_segun_el_modelo: s.verdict == "pass",
        // Lo que pide el juez entra al prompt del reintento: una línea, sin comillas y con tope.
        instrucciones_de_correccion: limpiar_instruccion_del_juez(&s.fix_instructions),
        fallo_del_juez: false,
        lecturas: s
            .critical_data
            .into_iter()
            .map(|d| Lectura {
                campo: Some(d.field),
                encontrado: d.found,
            })
            .collect(),
    }
}

/// Todo lo que cambia entre las dos láminas de un flyer con IA.
struct PedidoDeLamina<'a> {
    aspecto: AspectoFlyer,
    numero: u16,
    texto: &'a str,
    escena: &'a str,
    evento_tipo: &'a str,
    esperado: &'a Value,
    datos: &'a DatosCriticos,
}

/// Pinta una lámina del flyer con IA, la juzga contra los datos críticos y, si no pasa, la rehace una vez: edita la imagen
/// anterior si hay correcciones, o la genera de nuevo si no. Si tampoco pasa, se entrega con un aviso de calidad.
async fn lamina_con_ia<M: Modelos, P: Prompts, R: Reloj>(
    s: &mut Sesion<'_, M, P, R>,
    p: &PedidoDeLamina<'_>,
    paleta: &str,
) -> Result<(Vec<u8>, Option<AvisoDePublicacion>), ErrorProducir> {
    let plantilla = s.texto_de(ClavePrompt::FlyerVisual);
    let nombre = s.marca.nombre.clone();
    let (alto, aviso_zona) = match p.aspecto {
        AspectoFlyer::Feed4x5 => (ALTO_FEED, ""),
        AspectoFlyer::Historia9x16 => (
            ALTO_HISTORIA,
            "Historia 9:16: el 14% superior y el 14% inferior quedan sin texto (zonas seguras de Meta).",
        ),
    };
    let mut intento: u8 = 1;
    let mut anterior: Option<Vec<u8>> = None;
    let mut correccion = String::new();
    loop {
        let prompt = rellenar(
            plantilla,
            &[
                ("event_kind", p.evento_tipo),
                ("brand_name", &nombre),
                ("format_label", etiqueta_de(p.aspecto)),
                ("palette", paleta),
                ("visual", p.escena),
                ("text_block", p.texto),
                ("layout_block", aviso_zona),
                ("fix_block", &correccion),
            ],
        );
        let referencias: Vec<Vec<u8>> = anterior.iter().cloned().collect();
        let png = s.pintar(prompt, referencias, ANCHO, alto).await?;
        let informe = informe_del_dominio(
            s.juzgar::<SalidaQaFlyer>(ClavePrompt::FlyerQa, "esperado", p.esperado, vec![png.clone()])
                .await?,
        );
        let resultado = juzgar_flyer(&informe, p.datos, &[]);
        if resultado.pasa {
            return Ok((png, None));
        }
        if !debe_reintentar(false, intento, &[]) {
            let motivo = if resultado.instrucciones_de_correccion.is_empty() {
                "el juez la rechazó".to_owned()
            } else {
                resultado.instrucciones_de_correccion.chars().take(200).collect()
            };
            return Ok((png, Some(de_calidad(p.numero, &motivo))));
        }
        let instruccion =
            instruccion_de_reintento(&resultado.instrucciones_de_correccion).unwrap_or_default();
        match estrategia_de_reintento(&resultado.instrucciones_de_correccion, true) {
            EstrategiaDeReintento::EditarElAnterior => {
                correccion = format!("{instruccion} Edita la imagen adjunta cambiando solo lo indicado.");
                anterior = Some(png);
            }
            EstrategiaDeReintento::GenerarDeNuevo => {
                correccion = instruccion;
                anterior = None;
            }
        }
        intento += 1;
    }
}

/// Dibuja las dos láminas con las plantillas de `render`. Lo que el servicio marca como incorrecto se entrega con aviso.
async fn laminas_con_plantilla<Rn: Render>(
    render: &Rn,
    clave: &str,
    pb: &PublicacionFlyer,
    vinetas: &[String],
    datos: &DatosCriticos,
    titulo: &str,
) -> Result<(Vec<Vec<u8>>, Vec<AvisoDePublicacion>), ErrorProducir> {
    let vacio_a_none = |t: &str| Some(t.trim().to_owned()).filter(|t| !t.is_empty());
    let laminas = ASPECTOS
        .iter()
        .zip(1u32..)
        .map(|(aspecto, numero)| LaminaFlyer {
            aspecto: *aspecto,
            numero,
            total: 2,
            antetitulo: vacio_a_none(&pb.kicker),
            titular: titulo.to_owned(),
            apoyo: vacio_a_none(&pb.subtitle),
            puntos: vinetas.to_vec(),
            datos: datos
                .iter()
                .filter(|d| d.campo != CampoCritico::Titulo)
                .map(|d| DatoFlyer {
                    campo: d.campo.etiqueta().to_owned(),
                    valor: d.valor.clone(),
                })
                .collect(),
            llamada: vacio_a_none(&pb.cta_text),
            foto: None,
            requiere_persona: false,
            banderas: Vec::new(),
        })
        .collect();
    let resultado = render
        .flyer(&PedidoFlyer {
            marca: clave.to_owned(),
            laminas,
            paleta: None,
        })
        .await?;
    let avisos = de_render(&resultado);
    let mut imagenes = resultado.laminas;
    imagenes.sort_by_key(|i| i.numero);
    if imagenes.len() != ASPECTOS.len() {
        return Err(ErrorProducir::Render(ErrorRender::RespuestaInvalida));
    }
    Ok((imagenes.into_iter().map(|i| i.png).collect(), avisos))
}

/// Produce el flyer como borrador: datos críticos del sistema → redactar → hashtags y caption → dos láminas (plantilla o IA
/// con juez) → avisos del dominio. Falla si el pedido no trae el evento.
pub(super) async fn producir<M, P, R, Rn>(
    s: &mut Sesion<'_, M, P, R>,
    p: &Pedido<'_>,
    render: &Rn,
) -> Result<Borrador, ErrorProducir>
where
    M: Modelos,
    P: Prompts,
    R: Reloj,
    Rn: Render,
{
    let evento =
        p.entrada.evento.as_ref().ok_or_else(|| {
            ErrorProducir::PedidoIncompleto("el flyer necesita los datos del evento".into())
        })?;
    let datos = DatosCriticos::del_evento(&evento_del_dominio(evento), false);
    let pedido_ia = encargo(s, p, evento);
    let salida: SalidaFlyer = s
        .redactar(
            ClavePrompt::FlyerEditorial,
            "redactar",
            "encargo",
            pedido_ia,
            |o: &SalidaFlyer| match o.publications.first() {
                Some(pb) if !pb.caption.trim().is_empty() => Ok(()),
                Some(_) => Err("el caption viene vacío".into()),
                None => Err("no trae ninguna propuesta".into()),
            },
        )
        .await?;
    let pb = salida
        .publications
        .into_iter()
        .next()
        .ok_or_else(|| ErrorProducir::SalidaInvalida {
            paso: "redactar",
            motivo: "no trae ninguna propuesta".into(),
        })?;
    let vinetas = normalizar_vinetas(&pb.bullets);
    let hashtags = normalizar_hashtags(s.marca.hashtag.as_deref(), &pb.hashtags, p.regla_red);
    let mut avisos: Vec<Aviso> = datos.avisos_de_largo();
    avisos.extend(avisar_textos_largos(
        Some(&pb.kicker),
        Some(&pb.subtitle),
        &vinetas,
    ));
    avisos.extend(avisar_promesa_prohibida(&[&pb.hook, &pb.caption, &pb.subtitle]));
    let texto = armar_texto(
        &TextoDelModelo {
            caption: &pb.caption,
            gancho: &pb.hook,
            cta: &pb.cta,
        },
        &hashtags,
        p.regla_red,
        &mut avisos,
    );
    avisos.extend(datos.aviso_de_caption(texto.como_texto()));
    let (pngs, avisos_de_calidad) = match s.marca.plantilla_render.clone() {
        Some(clave) => laminas_con_plantilla(render, &clave, &pb, &vinetas, &datos, &evento.titulo).await?,
        None => {
            let paleta = format!("color principal de la marca {}", s.marca.color);
            let texto_de_lamina = bloque_de_texto(&pb, &vinetas, &datos);
            let tipo = evento.tipo.as_deref().unwrap_or(TIPO_POR_DEFECTO);
            let mut pngs = Vec::with_capacity(ASPECTOS.len());
            let mut calidad = Vec::new();
            for (aspecto, numero) in ASPECTOS.iter().zip(1u16..) {
                let esperado = esperado(&pb, &vinetas, &datos, *aspecto, &paleta);
                let pedido = PedidoDeLamina {
                    aspecto: *aspecto,
                    numero,
                    texto: &texto_de_lamina,
                    escena: &pb.visual,
                    evento_tipo: tipo,
                    esperado: &esperado,
                    datos: &datos,
                };
                let (png, aviso) = lamina_con_ia(s, &pedido, &paleta).await?;
                pngs.push(png);
                calidad.extend(aviso);
            }
            (pngs, calidad)
        }
    };
    Ok(Borrador {
        formato: Formato::Flyer,
        proporcion: Proporcion::Retrato,
        titulo: evento.titulo.trim().to_owned(),
        texto: texto.como_texto().to_owned(),
        hashtags,
        laminas: pngs
            .into_iter()
            .zip(TITULOS)
            .map(|(png, t)| LaminaLista {
                titulo: Some(t.to_owned()),
                png,
            })
            .collect(),
        regla_laminas: ReglaLaminas::nueva(ASPECTOS.len(), ASPECTOS.len())?,
        avisos: juntar(&avisos, avisos_de_calidad),
        fuente_usada: None,
    })
}
