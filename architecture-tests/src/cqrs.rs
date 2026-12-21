//! CQRS ligero (sección 8 de `arquitectura.md` y spec 007): el código de consultas no escribe. Funciones puras con `std`:
//! las pruebas las aplican a los archivos reales de `modules/` y a fuentes y carpetas de mentira que deben fallar.
//!
//! Un archivo es de consultas si se llama `consultas.rs` o `lectura.rs`. En él no puede aparecer:
//! - una entidad, un dato de alta o de cambio del módulo (su lista está en [`MODULOS_CQRS`]);
//! - un nombre que empiece con `Guardar`, `Comandos` o `Escritura`, ni los módulos `escritura` y `comandos`;
//! - SQL que escribe o cambia la estructura (`INSERT`, `UPDATE`, `DELETE`, `COPY`, `CREATE`…);
//! - un `use …::*`: no se sabría qué trae, y podría traer un puerto de escritura.
//!
//! No hay excepciones: si hiciera falta una, tendría que escribirse aquí, atada a un archivo y a una función, y el dueño
//! tendría que aprobarla.

pub use crate::lexico::{Separado, separar};
use std::fs;
use std::path::{Path, PathBuf};

/// Lo que el código de consultas de un módulo no puede nombrar: sus entidades y sus tipos de escritura.
pub struct ReglasModulo {
    pub modulo: &'static str,
    pub prohibidos: &'static [&'static str],
}

/// Los módulos con CQRS ligero y lo que sus consultas no pueden nombrar (entidades, datos de alta o de cambio y el
/// error de guardar). Además, para todos, lo que dice [`motivo_de_nombre`].
pub const MODULOS_CQRS: [ReglasModulo; 13] = [
    ReglasModulo {
        modulo: "empresas",
        prohibidos: &[
            "Empresa",
            "NuevaEmpresa",
            "CambiosEmpresa",
            "CrearEmpresa",
            "EditarEmpresa",
            "CargarEmpresa",
            "ErrorGuardar",
            "Marca",
            "NuevaMarca",
            "CambiosMarca",
            "CrearMarca",
            "EditarMarca",
            "CargarMarca",
            "ErrorGuardarMarca",
        ],
    },
    ReglasModulo {
        modulo: "usuarios",
        prohibidos: &[
            "Miembro",
            "NuevoMiembro",
            "Rol",
            "AgregarPersona",
            "CambiarRol",
            "CambiarPermisos",
            "RolConPermisos",
            "ErrorGuardar",
            "Invitacion",
            "NuevaInvitacion",
            "InvitarPersona",
            "AltaInvitacion",
            "ErrorGuardarInvitacion",
        ],
    },
    ReglasModulo {
        modulo: "contactos",
        prohibidos: &[
            "Contacto",
            "NuevoContacto",
            "CambiosContacto",
            "Identidad",
            "Consentimiento",
            "NuevoConsentimiento",
            "CrearContacto",
            "EditarContacto",
            "RegistrarConsentimiento",
            "ErrorGuardar",
        ],
    },
    ReglasModulo {
        modulo: "conversaciones",
        prohibidos: &[
            "Conversacion",
            "DatosConversacion",
            "Cambio",
            "Accion",
            "MensajeNuevo",
            "MensajeDelEquipo",
            "NuevoPase",
            "Saliente",
            "Plantilla",
            "ResponderChat",
            "PasarChat",
            "ResolverChat",
            "Anotar",
            "EntranteDeContacto",
            "ErrorGuardar",
        ],
    },
    ReglasModulo {
        modulo: "seguimiento",
        prohibidos: &[
            "Oportunidad",
            "NuevaOportunidad",
            "CambioDeEtapa",
            "NuevaInteraccion",
            "AutorInteraccion",
            "CrearOportunidad",
            "MoverDeEtapa",
            "CambiarAsesor",
            "RegistrarInteraccion",
            "OportunidadGuardada",
            "TareaGuardada",
            "TareaHecha",
            "InteraccionGuardada",
            "ErrorGuardar",
        ],
    },
    // Spec 020 (fase 5, ventas): sus consultas leen cifras y no cargan pedidos, pagos ni reembolsos del dominio.
    ReglasModulo {
        modulo: "ventas",
        prohibidos: &[
            "Producto",
            "Pedido",
            "ItemPedido",
            "Pago",
            "Reembolso",
            "EnlacePago",
            "Cambio",
            "PedidoCargado",
            "ProductoCargado",
            "ReembolsoCargado",
            "PedidoGuardado",
            "PedidoPorGuardar",
            "DatosProducto",
            "DatosPedido",
            "DatosEnlace",
            "DatosPago",
            "DatosReembolso",
            "CambiosProducto",
            "ServicioComandosVentas",
            "ErrorGuardar",
        ],
    },
    // Spec 012 (agente de publicaciones). Además de lo de cada lista, vale lo de [`motivo_de_nombre`]: nada que empiece con
    // `Guardar`, `Comandos` o `Escritura`.
    ReglasModulo {
        modulo: "archivos",
        prohibidos: &[
            "Archivo",
            "NuevoArchivo",
            "CalcularHuella",
            "ErrorGuardar",
            "ErrorGuardarArchivo",
        ],
    },
    ReglasModulo {
        modulo: "ia",
        prohibidos: &[
            "Conexion",
            "Ruta",
            "Trabajo",
            "NuevoTrabajo",
            "NuevaEjecucion",
            "CierreEjecucion",
            "CambioConexion",
            // Spec 025: los datos de alta y de escritura de los documentos.
            "NuevoDocumento",
            "DatosDocumento",
            "RolesDocumento",
            "SubirDocumento",
            "ResultadoSubida",
            "LotePendiente",
            "EstadoActual",
        ],
    },
    ReglasModulo {
        modulo: "publicaciones",
        prohibidos: &[
            "Publicacion",
            "PublicacionNueva",
            "PublicacionCargada",
            "CargarPublicacion",
            "DejarPorAprobar",
            "ErrorGuardarPublicacion",
            // Spec 023: el lado de los comandos de aprobar y publicar.
            "CargarSalida",
            "PiezaParaDecidir",
            "DestinoGuardado",
            "DecidirPublicacion",
            "Aprobacion",
            "Devolucion",
            "FijarDestinos",
            "Movimiento",
            "ComandoRepetido",
            "ColaSalidas",
            "Registro",
        ],
    },
    // Spec 020 (fase 5, eventos): sus consultas leen vistas y cifras y no cargan inscripciones, esperas ni recordatorios del dominio.
    ReglasModulo {
        modulo: "eventos",
        prohibidos: &[
            "Inscripcion",
            "EsperaDeCupo",
            "FechaEvento",
            "Recordatorio",
            "NuevaFecha",
            "NuevaInscripcion",
            "NuevoEvento",
            "NuevoProducto",
            "NuevaInscripcionPedida",
            "InscripcionHecha",
            "InscripcionCargada",
            "RecordatorioCargado",
            "RecordatorioAProgramar",
            "RecordatorioReprogramado",
            "EventoCreado",
            "EventoAntes",
            "CambioEvento",
            "OfertaHecha",
            "ErrorGuardar",
            "VentasEnTransaccion",
        ],
    },
    // Spec 024 (B1): las consultas de anuncios leen vistas de cuentas y recursos; nunca sus datos de alta o de cambio.
    ReglasModulo {
        modulo: "anuncios",
        prohibidos: &[
            "NuevaCuenta",
            "NuevoRecurso",
            "CambioCuenta",
            "DatosCuenta",
            "PedidoRecurso",
            "PedidoCambioCuenta",
            "ErrorGuardar",
        ],
    },
    // Spec 024 (B1): las consultas de campañas leen vistas; no nombran la campaña nueva, los cambios, la regla de preguntas ni
    // las comprobaciones.
    ReglasModulo {
        modulo: "campanas",
        prohibidos: &[
            "NuevaCampana",
            "CambioDeCampana",
            "DatosNuevaCampana",
            "PedidoLanding",
            "PedidoPregunta",
            "Operacion",
            "Comprobacion",
            "ErrorGuardar",
        ],
    },
    // Spec 041 (Studios): sus consultas leen vistas y no cargan la producción, el material ni el perfil del dominio, ni usan los
    // tipos de escritura (revisión, plan guardado, resultado de crear o de cambiar).
    ReglasModulo {
        modulo: "studios",
        prohibidos: &[
            "Produccion",
            "ProduccionGuardada",
            "DatosProduccion",
            "Material",
            "DatosMaterial",
            "PerfilMarca",
            "PlanEdicion",
            "NuevaRevision",
            "PlanGuardado",
            "Creada",
            "Cambio",
            "Registrado",
            "BuscarProduccion",
            "EscribirProducciones",
            "Materiales",
            "Transcripciones",
            "Planes",
            "ColaProducciones",
        ],
    },
];

/// Los módulos que no tienen adaptador de entrada HTTP: sus consultas viven en `application` y `outbound`, y nadie les pide
/// un archivo de consultas en `inbound`. Quitar un módulo de esta lista cuando gane rutas hace que la regla vuelva a exigirlo.
/// `ia` salió de la lista con la spec 025: ganó las rutas de documentos (`ia/inbound/src/consultas.rs`).
pub const SIN_ENTRADA_HTTP: [&str; 1] = ["archivos"];

/// Todo nombre que empiece así es de escritura o de comandos: puertos `Guardar…`, servicios y puertos `Comandos…` y
/// adaptadores `Escritura…`.
const PREFIJOS_DE_ESCRITURA: [&str; 3] = ["Guardar", "Comandos", "Escritura"];

/// Módulos de archivo que son del lado de los comandos.
const MODULOS_DE_ESCRITURA: [&str; 2] = ["escritura", "comandos"];

/// Palabras de SQL que escriben o cambian la estructura.
const SQL_QUE_ESCRIBE: [&str; 10] = [
    "INSERT", "UPDATE", "DELETE", "TRUNCATE", "MERGE", "COPY", "CALL", "CREATE", "ALTER", "DROP",
];

/// Un archivo es de consultas si se llama `consultas.rs` o `lectura.rs`: el nombre marca el lado.
const NOMBRES_DE_CONSULTAS: [&str; 2] = ["consultas", "lectura"];

/// Las capas de un módulo donde viven consultas.
const CAPAS_CON_CONSULTAS: [&str; 3] = ["application", "inbound", "outbound"];

/// Las palabras de un fuente (letras, dígitos y `_`) con su número de línea. La usan esta prueba de CQRS y la de UUID v7
/// (`tests/uuid_v7.rs`).
pub fn palabras(fuente: &str) -> impl Iterator<Item = (usize, &str)> {
    fuente.lines().enumerate().flat_map(|(n, linea)| {
        linea
            .split(|ch: char| !(ch.is_alphanumeric() || ch == '_'))
            .filter(|p| !p.is_empty())
            .map(move |p| (n + 1, p))
    })
}

/// ¿Por qué este nombre del código no puede estar en una consulta? `None` si puede.
fn motivo_de_nombre(palabra: &str, prohibidos: &[&str]) -> Option<&'static str> {
    if prohibidos.contains(&palabra) {
        Some("entidad o tipo de escritura del módulo")
    } else if PREFIJOS_DE_ESCRITURA.iter().any(|p| palabra.starts_with(p))
        || MODULOS_DE_ESCRITURA.contains(&palabra)
    {
        Some("puerto, servicio o adaptador de escritura")
    } else {
        None
    }
}

/// Las líneas de los `use` del código que traen todo con `*`. Cada sentencia termina en `;`; el `use` es la palabra `use`
/// y lo que sigue hasta el `;` (así una multiplicación en otro lugar no cuenta).
fn imports_con_asterisco(codigo: &str) -> impl Iterator<Item = usize> + '_ {
    codigo
        .split(';')
        .scan(1, |linea, sentencia| {
            let inicio = *linea;
            *linea += sentencia.matches('\n').count();
            Some((inicio, sentencia))
        })
        .filter_map(|(inicio, s)| {
            let uso = s.match_indices("use").map(|(i, _)| i).find(|&i| {
                let es_palabra = |ch: Option<char>| ch.is_some_and(|x| x.is_alphanumeric() || x == '_');
                !es_palabra(s[..i].chars().next_back()) && !es_palabra(s[i + 3..].chars().next())
            })?;
            s[uso..]
                .contains('*')
                .then(|| inicio + s[..uso].matches('\n').count())
        })
}

/// Revisa el fuente de un archivo de consultas y devuelve una línea por cada cosa de escritura que nombra:
/// `archivo:línea: palabra (motivo)`, en el orden del archivo. Vacío = cumple.
pub fn escrituras_en_consultas(archivo: &str, fuente: &str, prohibidos: &[&str]) -> Vec<String> {
    let Separado { codigo, textos } = separar(fuente);
    let en_nombres = palabras(&codigo)
        .filter_map(|(l, p)| motivo_de_nombre(p, prohibidos).map(|m| (l, format!("{p} ({m})"))));
    let en_sql = palabras(&textos)
        .filter(|(_, p)| SQL_QUE_ESCRIBE.contains(&p.to_ascii_uppercase().as_str()))
        .map(|(l, p)| (l, format!("{p} (SQL que escribe)")));
    let en_imports =
        imports_con_asterisco(&codigo).map(|l| (l, "use con * (no se sabe qué trae: nómbralo)".to_owned()));
    let mut todo: Vec<(usize, String)> = en_nombres.chain(en_sql).chain(en_imports).collect();
    todo.sort_by_key(|(l, _)| *l);
    todo.into_iter()
        .map(|(l, m)| format!("{archivo}:{l}: {m}"))
        .collect()
}

/// Todos los `.rs` de una carpeta, recursivamente y en orden.
fn archivos_rs(carpeta: &Path) -> Vec<PathBuf> {
    let mut rutas: Vec<PathBuf> = fs::read_dir(carpeta)
        .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    rutas.sort();
    rutas
        .into_iter()
        .flat_map(|r| {
            if r.is_dir() {
                archivos_rs(&r)
            } else if r.extension().is_some_and(|x| x == "rs") {
                vec![r]
            } else {
                Vec::new()
            }
        })
        .collect()
}

/// Los archivos de consultas de un módulo, por capa: los `.rs` de `modulos/<modulo>/<capa>/src` cuyo nombre es
/// `consultas` o `lectura`. Devuelve (capa, ruta desde `modulos`).
fn archivos_de_consultas(modulos: &Path, modulo: &str) -> Vec<(&'static str, String)> {
    CAPAS_CON_CONSULTAS
        .iter()
        .flat_map(|capa| {
            archivos_rs(&modulos.join(modulo).join(capa).join("src"))
                .into_iter()
                .filter(|r| {
                    r.file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| NOMBRES_DE_CONSULTAS.contains(&s))
                })
                .filter_map(move |r| {
                    let relativa = r.strip_prefix(modulos).ok()?.to_str()?.to_owned();
                    Some((*capa, relativa))
                })
        })
        .collect()
}

/// Revisa los archivos de consultas de cada módulo de `modulos` (la carpeta `modules/`). Un módulo con reglas en
/// `reglas` debe tener al menos un archivo de consultas en cada capa (si no, la prueba no vigilaría nada). Devuelve las
/// violaciones; vacío = cumple.
pub fn revisar_consultas(modulos: &Path, reglas: &[ReglasModulo]) -> Vec<String> {
    let Ok(entradas) = fs::read_dir(modulos) else {
        return vec![format!("no se pudo leer {}", modulos.display())];
    };
    let mut nombres: Vec<String> = entradas
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    nombres.sort();
    nombres
        .iter()
        .flat_map(|modulo| {
            let regla = reglas.iter().find(|r| r.modulo == modulo);
            let archivos = archivos_de_consultas(modulos, modulo);
            let faltan = CAPAS_CON_CONSULTAS
                .iter()
                .filter(|_| regla.is_some())
                .filter(|capa| !(**capa == "inbound" && SIN_ENTRADA_HTTP.contains(&modulo.as_str())))
                .filter(|capa| !archivos.iter().any(|(c, _)| c == *capa))
                .map(|capa| {
                    format!("{modulo}/{capa}: no hay archivo de consultas (consultas.rs o lectura.rs)")
                })
                .collect::<Vec<_>>();
            let prohibidos = regla.map_or(&[][..], |r| r.prohibidos);
            let escrituras = archivos.into_iter().flat_map(|(_, ruta)| {
                let fuente = fs::read_to_string(modulos.join(&ruta)).unwrap_or_default();
                escrituras_en_consultas(&ruta, &fuente, prohibidos)
            });
            faltan.into_iter().chain(escrituras).collect::<Vec<_>>()
        })
        .collect()
}
