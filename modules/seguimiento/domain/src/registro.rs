//! El registro de quien llega por una landing o un formulario de Meta, ya validado: lo que se guarda en el lead, sus respuestas y
//! la oportunidad con su cadencia. Se valida una vez, en la frontera, y no puede existir inválido (spec 027-R1). No lee la hora
//! (ARCH-05): la recibe. Lo arma el caso de uso `RegistrarDesdeLanding` y lo guarda el almacén de seguimiento.

use crate::cadencia::{TareaNueva, cadencia_de};
use crate::valores::{ErrorDato, Origen};
use kernel::{CampanaId, CoberturaConsentimiento, MarcaId, PreguntaId};
use std::collections::HashSet;
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántas respuestas admite un registro.
pub const MAX_RESPUESTAS: usize = 50;
/// Cuántos valores admite una respuesta (una opción múltiple): se cuentan antes de recorrer ninguno.
pub const MAX_VALORES: usize = 20;
/// Largo máximo de una respuesta (todos sus valores juntos, uno por línea), como la tabla `lead_respuestas`.
pub const MAX_RESPUESTA: usize = 2_000;
const MAX_ID_EXTERNO: usize = 200;
const MAX_CODIGO_CAMPANA: usize = 60;
const MAX_PUBLICIDAD: usize = 300;
const MAX_VERSION: usize = 40;
const MAX_TEXTO: usize = 2_000;
/// Lo que se lee de la landing nunca se mira más allá de esto, antes de contar caracteres (un texto de 100 000 se rechaza sin
/// recorrerlo entero).
const TOPE_DE_ENTRADA: usize = 8_000;

/// Lo que llega, todavía sin validar. Es un préstamo de los textos de `RegistroLanding` (seguimiento-api): el dominio no depende
/// de la API. Su `Debug` no imprime datos personales.
#[derive(Clone)]
pub struct DatosDeLead<'a> {
    pub id_externo: &'a str,
    pub origen: Origen,
    pub marca: MarcaId,
    pub campana: Option<CampanaId>,
    pub producto: Option<Uuid>,
    pub codigo_campana: Option<&'a str>,
    pub nombre: &'a str,
    pub telefono: &'a str,
    pub correo: Option<&'a str>,
    /// La versión y el texto del consentimiento que se le mostró: se validan aquí para que un registro con un texto malo no deje ni
    /// el contacto (contactos los vuelve a validar y es quien los guarda).
    pub consentimiento_version: &'a str,
    pub consentimiento_texto: &'a str,
    /// Lo que cubre esa aceptación: no puede ir vacío (contactos guarda una fila por cobertura y quita las repetidas).
    pub cubre: &'a [CoberturaConsentimiento],
    /// De qué publicidad llegó: nombre del dato y su valor si vino (`utm_source`, `fbclid`…).
    pub publicidad: Vec<(&'static str, Option<&'a str>)>,
    /// Cada pregunta con sus valores; una opción múltiple trae varios.
    pub respuestas: Vec<(PreguntaId, Vec<&'a str>)>,
    pub calificado: Option<bool>,
    pub puntaje: Option<i32>,
    /// `false` si la persona no terminó el formulario. Un registro de `FormularioMeta` es siempre completo.
    pub completo: bool,
}

impl std::fmt::Debug for DatosDeLead<'_> {
    /// De dónde llegó y cuántas respuestas trae; nunca los datos de la persona.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DatosDeLead")
            .field("origen", &self.origen)
            .field("marca", &self.marca)
            .field("respuestas", &self.respuestas.len())
            .field("completo", &self.completo)
            .finish_non_exhaustive()
    }
}

/// El registro validado y con su cadencia: lo único que el almacén sabe guardar. Su `Debug` no imprime datos personales.
#[derive(Clone, PartialEq, Eq)]
pub struct NuevoLead {
    pub id_externo: String,
    pub origen: Origen,
    pub marca: MarcaId,
    pub campana: Option<CampanaId>,
    pub producto: Option<Uuid>,
    pub codigo_campana: Option<String>,
    pub nombre: String,
    pub telefono: String,
    pub correo: Option<String>,
    /// Solo los datos que vinieron, con su nombre estable.
    pub publicidad: Vec<(&'static str, String)>,
    /// Una fila por pregunta; los valores de una opción múltiple van uno por línea (no pueden traer saltos, así no hay ambigüedad).
    pub respuestas: Vec<(PreguntaId, String)>,
    pub calificado: Option<bool>,
    pub puntaje: Option<i32>,
    /// Si el lead nace (o se completa) terminado: lo que dijo quien llama, y siempre `true` para un formulario de Meta, que llega
    /// entero.
    pub completo: bool,
    pub ingreso: OffsetDateTime,
    /// La cadencia fija de cuatro tareas, para la oportunidad si hay que crearla (no se arma de nuevo al reusar una abierta).
    pub tareas: Vec<TareaNueva>,
}

impl std::fmt::Debug for NuevoLead {
    /// De dónde llegó, cuántas respuestas trae y cuándo; nunca los datos de la persona.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NuevoLead")
            .field("origen", &self.origen)
            .field("marca", &self.marca)
            .field("respuestas", &self.respuestas.len())
            .field("completo", &self.completo)
            .field("ingreso", &self.ingreso)
            .finish_non_exhaustive()
    }
}

/// Un error del campo con su motivo.
fn error(campo: &'static str, motivo: &str) -> ErrorDato {
    ErrorDato {
        campo,
        motivo: motivo.into(),
    }
}

/// Un texto limpio de `min` a `max` caracteres y sin caracteres de control (un salto de línea también lo es).
fn texto(campo: &'static str, valor: &str, min: usize, max: usize) -> Result<String, ErrorDato> {
    texto_con(campo, valor, min, max, false)
}

/// ¿El texto pasa del tope de entrada? Mide los bytes (`len()` es O(1)): es lo primero que se mira, antes de contar caracteres o
/// buscar controles, para que un texto hostil gigante se rechace sin recorrerlo.
fn pasa_del_tope(valor: &str) -> bool {
    valor.len() > TOPE_DE_ENTRADA
}

/// Como [`texto`], pero con `con_saltos` deja pasar los saltos de línea (el texto del consentimiento los puede traer). Rechaza
/// primero por el tope de entrada ([`pasa_del_tope`]) y solo después recorre el texto.
fn texto_con(
    campo: &'static str,
    valor: &str,
    min: usize,
    max: usize,
    con_saltos: bool,
) -> Result<String, ErrorDato> {
    if pasa_del_tope(valor) {
        return Err(error(campo, "texto vacío, muy largo o con caracteres de control"));
    }
    let limpio = valor.trim();
    let largo = limpio.chars().count();
    let control = limpio
        .chars()
        .any(|c| c.is_control() && !(con_saltos && (c == '\n' || c == '\r')));
    if !(min..=max).contains(&largo) || control {
        return Err(error(campo, "texto vacío, muy largo o con caracteres de control"));
    }
    Ok(limpio.to_owned())
}

/// Una validación liviana del correo (lo estricto es de contactos): una sola `@`, un punto en el dominio y sin espacios.
fn correo(valor: &str) -> Result<String, ErrorDato> {
    let c = texto("correo", valor, 3, 254)?;
    let valido = c.split_once('@').is_some_and(|(local, dominio)| {
        !local.is_empty()
            && !dominio.contains('@')
            && dominio.contains('.')
            && !dominio.starts_with('.')
            && !dominio.ends_with('.')
            && !c.chars().any(char::is_whitespace)
    });
    if valido {
        Ok(c)
    } else {
        Err(error("correo", "escribe un correo como nombre@empresa.com"))
    }
}

/// ¿Caben las respuestas? Como máximo [`MAX_RESPUESTAS`], cada una con hasta [`MAX_VALORES`] valores. Recibe solo cantidades y mira
/// cuántas son antes de pedir la primera de `valores`: la usan el caso de uso, antes de copiar nada, y [`NuevoLead::validar`].
pub fn respuestas_caben(cuantas: usize, mut valores: impl Iterator<Item = usize>) -> Result<(), ErrorDato> {
    if cuantas > MAX_RESPUESTAS {
        return Err(error("respuestas", "son demasiadas"));
    }
    if valores.any(|n| n > MAX_VALORES) {
        return Err(error("respuestas", "una respuesta trae demasiados valores"));
    }
    Ok(())
}

/// Las respuestas: primero si caben ([`respuestas_caben`]),
/// sin repetir pregunta, cada valor limpio y las de cero valores se omiten (una pregunta sin responder).
fn respuestas(entradas: &[(PreguntaId, Vec<&str>)]) -> Result<Vec<(PreguntaId, String)>, ErrorDato> {
    respuestas_caben(entradas.len(), entradas.iter().map(|(_, v)| v.len()))?;
    let mut vistas = HashSet::new();
    let mut salida = Vec::new();
    for (pregunta, valores) in entradas {
        if !vistas.insert(*pregunta) {
            return Err(error("respuestas", "una pregunta viene repetida"));
        }
        if valores.is_empty() {
            continue;
        }
        let limpios = valores
            .iter()
            .map(|v| texto("respuestas", v, 1, MAX_RESPUESTA))
            .collect::<Result<Vec<_>, _>>()?;
        let junto = limpios.join("\n");
        if junto.chars().count() > MAX_RESPUESTA {
            return Err(error("respuestas", "una respuesta es muy larga"));
        }
        salida.push((*pregunta, junto));
    }
    Ok(salida)
}

impl NuevoLead {
    /// Valida y limpia todo (el primer error dice su campo) y arma la cadencia desde `ingreso`. El teléfono NO se valida aquí: lo
    /// hace contactos (E.164) y es lo primero que toca, así que un teléfono malo no deja nada.
    pub fn validar(d: DatosDeLead<'_>, ingreso: OffsetDateTime) -> Result<Self, ErrorDato> {
        texto("version", d.consentimiento_version, 1, MAX_VERSION)?;
        texto_con("texto", d.consentimiento_texto, 1, MAX_TEXTO, true)?;
        if d.cubre.is_empty() {
            return Err(error("cubre", "debe cubrir al menos una finalidad y canal"));
        }
        let publicidad = d
            .publicidad
            .into_iter()
            .filter_map(|(nombre, valor)| valor.map(|v| (nombre, v)))
            .map(|(nombre, v)| texto("origen", v, 1, MAX_PUBLICIDAD).map(|t| (nombre, t)))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            id_externo: texto("id_externo", d.id_externo, 1, MAX_ID_EXTERNO)?,
            origen: d.origen,
            marca: d.marca,
            campana: d.campana,
            producto: d.producto,
            codigo_campana: d
                .codigo_campana
                .map(|c| texto("codigo_campana", c, 1, MAX_CODIGO_CAMPANA))
                .transpose()?,
            nombre: {
                // El tope va antes de juntar las palabras: `split_whitespace` también recorre el texto entero.
                if pasa_del_tope(d.nombre) {
                    return Err(error(
                        "nombre",
                        "texto vacío, muy largo o con caracteres de control",
                    ));
                }
                let n = d.nombre.split_whitespace().collect::<Vec<_>>().join(" ");
                texto("nombre", &n, 2, 120)?
            },
            telefono: d.telefono.to_owned(),
            correo: d.correo.map(correo).transpose()?,
            publicidad,
            respuestas: respuestas(&d.respuestas)?,
            calificado: d.calificado,
            puntaje: d.puntaje,
            completo: d.completo || d.origen == Origen::FormularioMeta,
            ingreso,
            tareas: cadencia_de(ingreso),
        })
    }

    /// La nota que queda en el historial cuando la persona ya tenía una oportunidad abierta de esa marca y se registra otra vez
    /// (decisión del dueño, 2026-12-17). La guarda el almacén en la misma transacción que el lead.
    pub const fn nota_de_regreso(&self) -> &'static str {
        match self.origen {
            Origen::FormularioMeta => "Se volvió a registrar desde un formulario de Meta.",
            Origen::Landing => "Se volvió a registrar desde una landing.",
            Origen::ClicWhatsapp | Origen::Whatsapp | Origen::Importacion => "Se volvió a registrar.",
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::hora_de_prueba::lima;

    const WHATSAPP: CoberturaConsentimiento = CoberturaConsentimiento {
        finalidad: kernel::FinalidadConsentimiento::Promociones,
        canal: kernel::CanalConsentimiento::Whatsapp,
    };

    fn base<'a>() -> DatosDeLead<'a> {
        DatosDeLead {
            id_externo: "reg-1",
            origen: Origen::Landing,
            marca: MarcaId::desde(Uuid::from_u128(1)),
            campana: None,
            producto: None,
            codigo_campana: Some("abc12345"),
            nombre: "  Ana   Pérez ",
            telefono: "+51987654321",
            correo: Some("ana@correo.com"),
            consentimiento_version: "2026-11-v1",
            consentimiento_texto: "Autorizo a RENASER a escribirme.\nPuedo pedir la baja.",
            cubre: &[WHATSAPP],
            publicidad: vec![("utm_source", Some("meta")), ("fbclid", None)],
            respuestas: vec![],
            calificado: Some(true),
            puntaje: Some(8),
            completo: true,
        }
    }

    fn ahora() -> OffsetDateTime {
        lima(2026, 12, 16, 10, 0)
    }

    fn campo(d: DatosDeLead<'_>) -> &'static str {
        NuevoLead::validar(d, ahora()).unwrap_err().campo
    }

    #[test]
    fn un_registro_valido_se_limpia_y_trae_su_cadencia() {
        // Aceptación: 027-A1
        let l = NuevoLead::validar(base(), ahora()).unwrap();
        assert_eq!(l.nombre, "Ana Pérez");
        assert_eq!(l.publicidad, vec![("utm_source", "meta".to_owned())]);
        assert_eq!(l.tareas.len(), 4);
        assert_eq!(l.tareas[0].vence_en, ahora());
    }

    #[test]
    fn un_formulario_de_meta_siempre_es_completo_y_una_landing_dice_lo_suyo() {
        // Aceptación: 027-A17
        let landing = |completo| NuevoLead::validar(DatosDeLead { completo, ..base() }, ahora()).unwrap();
        assert!(landing(true).completo);
        assert!(!landing(false).completo);
        let meta = |completo| {
            NuevoLead::validar(
                DatosDeLead {
                    origen: Origen::FormularioMeta,
                    completo,
                    ..base()
                },
                ahora(),
            )
            .unwrap()
        };
        assert!(meta(false).completo, "Meta entrega el formulario entero");
    }

    #[test]
    fn las_opciones_multiples_van_una_por_linea_y_sin_valores_no_se_guardan() {
        // Aceptación: 027-A1
        let (p1, p2, p3) = (
            PreguntaId::desde(Uuid::from_u128(11)),
            PreguntaId::desde(Uuid::from_u128(12)),
            PreguntaId::desde(Uuid::from_u128(13)),
        );
        let d = DatosDeLead {
            respuestas: vec![(p1, vec!["Lima", "Cusco"]), (p2, vec![]), (p3, vec![" Sí "])],
            ..base()
        };
        let l = NuevoLead::validar(d, ahora()).unwrap();
        assert_eq!(
            l.respuestas,
            vec![(p1, "Lima\nCusco".to_owned()), (p3, "Sí".to_owned())]
        );
    }

    #[test]
    fn cada_dato_malo_dice_su_campo() {
        // Aceptación: 027-A7
        let p = PreguntaId::desde(Uuid::from_u128(11));
        let largo = "x".repeat(MAX_RESPUESTA + 1);
        for (version, texto, esperado) in [
            ("", "t", "version"),
            ("v\u{0}", "t", "version"),
            ("v", " ", "texto"),
            ("v", "a\u{7}", "texto"),
        ] {
            let d = DatosDeLead {
                consentimiento_version: version,
                consentimiento_texto: texto,
                ..base()
            };
            assert_eq!(campo(d), esperado);
        }
        assert_eq!(campo(DatosDeLead { cubre: &[], ..base() }), "cubre");
        assert_eq!(
            campo(DatosDeLead {
                id_externo: "",
                ..base()
            }),
            "id_externo"
        );
        assert_eq!(
            campo(DatosDeLead {
                id_externo: &"i".repeat(201),
                ..base()
            }),
            "id_externo"
        );
        assert_eq!(
            campo(DatosDeLead {
                id_externo: "a\u{0}b",
                ..base()
            }),
            "id_externo"
        );
        assert_eq!(
            campo(DatosDeLead {
                nombre: "A",
                ..base()
            }),
            "nombre"
        );
        assert_eq!(
            campo(DatosDeLead {
                nombre: &"n".repeat(121),
                ..base()
            }),
            "nombre"
        );
        assert_eq!(
            campo(DatosDeLead {
                nombre: "Ana\u{7}",
                ..base()
            }),
            "nombre"
        );
        for c in ["sin-arroba", "a@b", "a b@c.com", "@c.com", "a@@c.com", ".@c.com."] {
            assert_eq!(
                campo(DatosDeLead {
                    correo: Some(c),
                    ..base()
                }),
                "correo",
                "{c}"
            );
        }
        assert_eq!(
            campo(DatosDeLead {
                codigo_campana: Some(&"c".repeat(61)),
                ..base()
            }),
            "codigo_campana"
        );
        assert_eq!(
            campo(DatosDeLead {
                publicidad: vec![("fbp", Some("a\nb"))],
                ..base()
            }),
            "origen"
        );
        assert_eq!(
            campo(DatosDeLead {
                respuestas: vec![(p, vec!["a"]), (p, vec!["b"])],
                ..base()
            }),
            "respuestas"
        );
        assert_eq!(
            campo(DatosDeLead {
                respuestas: vec![(p, vec!["a\nb"])],
                ..base()
            }),
            "respuestas"
        );
        assert_eq!(
            campo(DatosDeLead {
                respuestas: vec![(p, vec![&largo])],
                ..base()
            }),
            "respuestas"
        );
        assert_eq!(
            campo(DatosDeLead {
                respuestas: vec![(p, vec!["  "])],
                ..base()
            }),
            "respuestas"
        );
        let muchas: Vec<_> = (0..51u128)
            .map(|n| (PreguntaId::desde(Uuid::from_u128(n)), vec!["x"]))
            .collect();
        assert_eq!(
            campo(DatosDeLead {
                respuestas: muchas,
                ..base()
            }),
            "respuestas"
        );
        let junto = ["y".repeat(1_500), "z".repeat(1_500)];
        let refs: Vec<&str> = junto.iter().map(String::as_str).collect();
        assert_eq!(
            campo(DatosDeLead {
                respuestas: vec![(p, refs)],
                ..base()
            }),
            "respuestas"
        );
    }

    /// Lo que tarda `validar` en rechazar el dato, el mejor de tres intentos (así un corte del planificador no lo falsea).
    fn lo_que_tarda_en_rechazar(d: &DatosDeLead<'_>) -> std::time::Duration {
        (0..3)
            .map(|_| {
                let t = std::time::Instant::now();
                assert!(NuevoLead::validar(d.clone(), ahora()).is_err());
                t.elapsed()
            })
            .min()
            .unwrap()
    }

    #[test]
    fn una_respuesta_admite_hasta_veinte_valores_y_el_tope_se_mira_antes_de_recorrerlos() {
        // Aceptación: 027-A7
        // Seguridad: sin tope, una respuesta con millones de valores obliga a limpiar cada uno antes de rechazarla.
        let p = PreguntaId::desde(Uuid::from_u128(11));
        let veinte: Vec<&str> = vec!["x"; MAX_VALORES];
        assert!(
            NuevoLead::validar(
                DatosDeLead {
                    respuestas: vec![(p, veinte)],
                    ..base()
                },
                ahora()
            )
            .is_ok()
        );
        let veintiuno: Vec<&str> = vec!["x"; MAX_VALORES + 1];
        assert_eq!(
            campo(DatosDeLead {
                respuestas: vec![(p, veintiuno)],
                ..base()
            }),
            "respuestas"
        );
        // Con un valor malo AL FINAL de millones de buenos, el rechazo es por la cantidad y llega al instante.
        let muchos: Vec<&str> = vec!["x"; 5_000_000];
        let t = std::time::Instant::now();
        assert_eq!(
            campo(DatosDeLead {
                respuestas: vec![(p, muchos)],
                ..base()
            }),
            "respuestas"
        );
        assert!(
            t.elapsed() < std::time::Duration::from_millis(40),
            "tardó {:?}",
            t.elapsed()
        );
    }

    #[test]
    fn un_texto_que_pasa_del_tope_se_rechaza_antes_de_recorrerlo() {
        // Aceptación: 027-A7
        // Seguridad: un texto hostil de 64 MiB no cuesta CPU: se rechaza por su largo, sin contar caracteres ni buscar controles
        // (recorrerlo en una compilación de prueba tarda cientos de milisegundos; mirar su largo, microsegundos).
        let enorme = "x".repeat(64 * 1024 * 1024);
        for d in [
            DatosDeLead {
                consentimiento_texto: &enorme,
                ..base()
            },
            DatosDeLead {
                consentimiento_version: &enorme,
                ..base()
            },
            DatosDeLead {
                nombre: &enorme,
                ..base()
            },
            DatosDeLead {
                id_externo: &enorme,
                ..base()
            },
        ] {
            let tarda = lo_que_tarda_en_rechazar(&d);
            assert!(tarda < std::time::Duration::from_millis(40), "tardó {tarda:?}");
        }
    }

    #[test]
    fn un_texto_hostil_gigante_se_rechaza_sin_recorrerlo() {
        // Aceptación: 027-A7
        let enorme = "'; DROP TABLE x; --".repeat(10_000);
        assert_eq!(
            campo(DatosDeLead {
                nombre: &enorme,
                ..base()
            }),
            "nombre"
        );
        // Un texto con comillas y porcentajes es solo texto.
        let l = NuevoLead::validar(
            DatosDeLead {
                nombre: "O'Brien 100%_",
                ..base()
            },
            ahora(),
        )
        .unwrap();
        assert_eq!(l.nombre, "O'Brien 100%_");
    }
}
