//! CQRS ligero: el código de consultas no escribe. Aplica la regla a los archivos reales y comprueba, con fuentes y
//! carpetas de mentira, que una violación sí se detecta y que lo parecido no se marca.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use architecture_tests::cqrs::{
    MODULOS_CQRS, ReglasModulo, SIN_ENTRADA_HTTP, escrituras_en_consultas, revisar_consultas, separar,
};
use std::fs;
use std::path::{Path, PathBuf};

/// La carpeta `modules/` del workspace.
fn modulos() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules")
}

const EMPRESAS: &[&str] = MODULOS_CQRS[0].prohibidos;

/// Las violaciones de un fuente de mentira de consultas del módulo de empresas.
fn violaciones(fuente: &str) -> Vec<String> {
    escrituras_en_consultas("consultas.rs", fuente, EMPRESAS)
}

#[test]
fn las_consultas_de_empresas_usuarios_contactos_conversaciones_y_seguimiento_no_escriben() {
    let errores = revisar_consultas(&modulos(), &MODULOS_CQRS);
    assert!(errores.is_empty(), "violaciones:\n{}", errores.join("\n"));
}

#[test]
fn una_consulta_que_importa_un_puerto_de_escritura_se_detecta() {
    let e = violaciones("use crate::ports::outbound::{GuardarEmpresa, LeerEmpresas};");
    assert_eq!(
        e,
        vec!["consultas.rs:1: GuardarEmpresa (puerto, servicio o adaptador de escritura)"]
    );
}

#[test]
fn una_consulta_que_usa_la_entidad_o_un_dato_de_alta_se_detecta() {
    let e =
        violaciones("fn ver() {\n    let e = Empresa::reconstruir();\n    let n: NuevaEmpresa = todo();\n}");
    assert_eq!(
        e,
        vec![
            "consultas.rs:2: Empresa (entidad o tipo de escritura del módulo)",
            "consultas.rs:3: NuevaEmpresa (entidad o tipo de escritura del módulo)",
        ]
    );
}

#[test]
fn una_consulta_de_seguimiento_que_usa_una_entidad_o_un_puerto_de_escritura_se_detecta() {
    // Aceptación: 018-A23
    let seguimiento = MODULOS_CQRS
        .iter()
        .find(|r| r.modulo == "seguimiento")
        .unwrap()
        .prohibidos;
    let e = escrituras_en_consultas(
        "consultas.rs",
        "use crate::ports::outbound::{GuardarOportunidad, LeerBandeja};\n\
         fn ver() {\n    let o: Oportunidad = todo();\n    let c: CambioDeEtapa = todo();\n}\n\
         let sql = \"UPDATE seguimiento.oportunidades SET etapa = 'nuevo'\";",
        seguimiento,
    );
    assert_eq!(
        e,
        vec![
            "consultas.rs:1: GuardarOportunidad (puerto, servicio o adaptador de escritura)",
            "consultas.rs:3: Oportunidad (entidad o tipo de escritura del módulo)",
            "consultas.rs:4: CambioDeEtapa (entidad o tipo de escritura del módulo)",
            "consultas.rs:6: UPDATE (SQL que escribe)",
        ]
    );
    // Los nombres de las vistas y de las lecturas de seguimiento no se marcan.
    let limpia = escrituras_en_consultas(
        "lectura.rs",
        "use x::{LeadVista, FichaLeida, OportunidadId, LeerKanban, TareaLeida};\n\
         let sql = \"SELECT id FROM seguimiento.oportunidades WHERE empresa_id = $1\";",
        seguimiento,
    );
    assert!(limpia.is_empty(), "{limpia:?}");
}

#[test]
fn una_consulta_de_contactos_que_usa_una_entidad_o_un_puerto_de_escritura_se_detecta() {
    // Aceptación: 015-A18
    let contactos = MODULOS_CQRS
        .iter()
        .find(|r| r.modulo == "contactos")
        .unwrap()
        .prohibidos;
    let e = escrituras_en_consultas(
        "consultas.rs",
        "use crate::ports::outbound::{GuardarContacto, LeerContactos};\n\
         fn ver() {\n    let c: Contacto = todo();\n    let k: NuevoConsentimiento = todo();\n}\n\
         let sql = \"INSERT INTO contactos.consentimientos (x) VALUES (1)\";",
        contactos,
    );
    assert_eq!(
        e,
        vec![
            "consultas.rs:1: GuardarContacto (puerto, servicio o adaptador de escritura)",
            "consultas.rs:3: Contacto (entidad o tipo de escritura del módulo)",
            "consultas.rs:4: NuevoConsentimiento (entidad o tipo de escritura del módulo)",
            "consultas.rs:6: INSERT (SQL que escribe)",
        ]
    );
    // Los nombres de las vistas y de las consultas de contactos no se marcan.
    assert!(
        escrituras_en_consultas(
            "consultas.rs",
            "use x::{ContactoVista, ContactoItem, ConsultasContactos, LeerContactos, FiltroContactos};",
            contactos
        )
        .is_empty()
    );
}

#[test]
fn una_consulta_de_conversaciones_que_usa_una_entidad_o_un_puerto_de_escritura_se_detecta() {
    // Aceptación: 017-A31
    let chats = MODULOS_CQRS
        .iter()
        .find(|r| r.modulo == "conversaciones")
        .unwrap()
        .prohibidos;
    let e = escrituras_en_consultas(
        "consultas.rs",
        "use crate::ports::outbound::{GuardarCambio, LeerBandeja};\n\
         fn ver() {\n    let c: Conversacion = todo();\n    let p: Plantilla = todo();\n}\n\
         let sql = \"UPDATE conversaciones.conversaciones SET estado = 'esperando'\";",
        chats,
    );
    assert_eq!(
        e,
        vec![
            "consultas.rs:1: GuardarCambio (puerto, servicio o adaptador de escritura)",
            "consultas.rs:3: Conversacion (entidad o tipo de escritura del módulo)",
            "consultas.rs:4: Plantilla (entidad o tipo de escritura del módulo)",
            "consultas.rs:6: UPDATE (SQL que escribe)",
        ]
    );
    // Los nombres de las vistas y de las consultas de chats no se marcan.
    assert!(
        escrituras_en_consultas(
            "consultas.rs",
            "use x::{ChatResumenVista, PlantillaVista, ConsultasChats, LeerBandeja, FiltroBandeja, ConversacionId};",
            chats
        )
        .is_empty()
    );
}

#[test]
fn una_consulta_de_marcas_que_usa_la_entidad_o_los_tipos_de_escritura_de_marcas_se_detecta() {
    let e = violaciones(
        "use x::{CargarMarca, ErrorGuardarMarca, LeerMarcas};\nfn ver() {\n    let m: Marca = todo();\n    let n = NuevaMarca::validar();\n}",
    );
    assert_eq!(
        e,
        vec![
            "consultas.rs:1: CargarMarca (entidad o tipo de escritura del módulo)",
            "consultas.rs:1: ErrorGuardarMarca (entidad o tipo de escritura del módulo)",
            "consultas.rs:3: Marca (entidad o tipo de escritura del módulo)",
            "consultas.rs:4: NuevaMarca (entidad o tipo de escritura del módulo)",
        ]
    );
    // Lo de lectura de marcas no se marca.
    assert!(violaciones("use x::{LeerMarcas, MarcaVista, ConsultasMarcas, EstadoMarca};").is_empty());
}

#[test]
fn una_consulta_con_sql_que_escribe_se_detecta_en_mayusculas_o_minusculas() {
    let sql = [
        "INSERT INTO x",
        "update x set y = 1",
        "DELETE FROM x",
        "truncate x",
        "MERGE INTO x",
    ];
    for s in sql {
        let e = violaciones(&format!("let a = \"{s}\";"));
        assert_eq!(e.len(), 1, "{s}: {e:?}");
        assert!(e[0].ends_with("(SQL que escribe)"), "{e:?}");
    }
}

#[test]
fn una_consulta_con_copy_call_create_alter_o_drop_se_detecta() {
    let sql = [
        "COPY x FROM STDIN",
        "call hacer()",
        "CREATE TABLE x (a int)",
        "alter table x add column b int",
        "DROP TABLE x",
    ];
    for s in sql {
        let e = violaciones(&format!("let a = \"{s}\";"));
        assert_eq!(e.len(), 1, "{s}: {e:?}");
        assert!(e[0].ends_with("(SQL que escribe)"), "{e:?}");
    }
}

#[test]
fn el_sql_en_un_texto_crudo_o_en_varias_lineas_tambien_se_detecta() {
    assert_eq!(violaciones("let a = r#\"\n  UPDATE x SET y = 1\n\"#;").len(), 1);
    assert_eq!(violaciones("let a = \"SELECT 1\n   ; DELETE FROM x\";").len(), 1);
}

#[test]
fn una_consulta_que_usa_servicios_o_adaptadores_de_comandos_se_detecta() {
    let e = violaciones("use x::ComandosEmpresas;\nuse y::EscrituraEmpresasPg;\nuse crate::escritura::Algo;");
    assert_eq!(e.len(), 3, "{e:?}");
}

#[test]
fn un_use_con_asterisco_se_detecta_aunque_no_nombre_nada_prohibido() {
    for fuente in [
        "use crate::ports::outbound::*;",
        "use x::{LeerEmpresas, *};",
        "pub use x::y::*;",
        "use x::{\n    a,\n    *,\n};",
    ] {
        let e = violaciones(fuente);
        assert_eq!(e.len(), 1, "{fuente}: {e:?}");
        assert!(e[0].contains("use con *"), "{e:?}");
    }
    assert_eq!(
        violaciones("\n\nuse x::*;")[0],
        "consultas.rs:3: use con * (no se sabe qué trae: nómbralo)"
    );
}

#[test]
fn un_asterisco_que_no_es_un_import_no_se_marca() {
    assert!(
        violaciones("fn f(a: i32) -> i32 { a * 2 }\nuse x::y;\nfn g() {} use x::z;\nlet b = 3 * 4;")
            .is_empty()
    );
}

#[test]
fn leer_y_los_nombres_parecidos_no_se_marcan() {
    let fuente = "// Guardar, INSERT y Empresa en un comentario no cuentan.\n/* UPDATE */\n\
                  use x::{EmpresaVista, LeerEmpresas, EstadoEmpresa, ConsultasEmpresas};\n\
                  let sql = \"SELECT creado_en FROM empresas.empresas WHERE id = $1 // no es un comentario\";";
    assert!(violaciones(fuente).is_empty());
}

#[test]
fn una_comilla_doble_en_un_literal_de_caracter_no_abre_un_texto() {
    // Si `'"'` abriera un texto, `Empresa` quedaría «dentro» de él y no se vería.
    let e = violaciones("let c = '\"'; let e = Empresa::nueva();");
    assert_eq!(
        e,
        vec!["consultas.rs:1: Empresa (entidad o tipo de escritura del módulo)"]
    );
    // Lo mismo con los demás literales de carácter y con un lifetime.
    let e = violaciones("let a = '\\''; let b = '\\\\'; let c: &'a str = \"\"; let d = Empresa::nueva();");
    assert_eq!(e.len(), 1, "{e:?}");
}

#[test]
fn separar_no_mueve_las_lineas_ni_mezcla_codigo_y_textos() {
    let s = separar("a // uno\n/* dos\ntres */ b \"x // y\" 'c'\n");
    assert_eq!(s.codigo.lines().count(), 3);
    assert_eq!(s.textos.lines().count(), 3);
    assert!(
        s.codigo.contains('a')
            && s.codigo.contains('b')
            && !s.codigo.contains("uno")
            && !s.codigo.contains('x')
    );
    assert!(s.textos.contains("x // y") && !s.textos.contains('b') && !s.textos.contains("tres"));
}

/// Una carpeta `modules/` de mentira en el directorio temporal, con un módulo `ventas` cuyas tres capas tienen su
/// archivo de consultas. `contenido` es el de `application`.
fn modulos_de_mentira(nombre: &str, contenido: &str, con_inbound: bool) -> PathBuf {
    let raiz = std::env::temp_dir().join(format!("crm-arq-consultas-{}-{nombre}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    for capa in ["application", "inbound", "outbound"] {
        if capa == "inbound" && !con_inbound {
            continue;
        }
        let src = raiz.join("ventas").join(capa).join("src");
        fs::create_dir_all(&src).unwrap();
        let nombre_archivo = if capa == "outbound" {
            "lectura.rs"
        } else {
            "consultas.rs"
        };
        let texto = if capa == "application" {
            contenido
        } else {
            "pub fn ver() {}"
        };
        fs::write(src.join(nombre_archivo), texto).unwrap();
    }
    raiz
}

const VENTAS: [ReglasModulo; 1] = [ReglasModulo {
    modulo: "ventas",
    prohibidos: &["Venta"],
}];

#[test]
fn en_una_carpeta_de_mentira_la_consulta_que_escribe_hace_fallar_la_regla() {
    let limpia = modulos_de_mentira("limpia", "pub fn ver() { let _ = \"SELECT 1\"; }", true);
    assert!(revisar_consultas(&limpia, &VENTAS).is_empty());

    let sucia = modulos_de_mentira(
        "sucia",
        "use x::GuardarVenta;\nfn ver() { let _ = Venta::nueva(); }",
        true,
    );
    let e = revisar_consultas(&sucia, &VENTAS);
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(e[0].starts_with("ventas/application/src/consultas.rs:1: GuardarVenta"));
    assert!(e[1].starts_with("ventas/application/src/consultas.rs:2: Venta"));
    let _ = (fs::remove_dir_all(limpia), fs::remove_dir_all(sucia));
}

#[test]
fn en_una_carpeta_de_mentira_el_use_con_asterisco_hace_fallar_la_regla() {
    let raiz = modulos_de_mentira("asterisco", "use crate::ports::*;", true);
    let e = revisar_consultas(&raiz, &VENTAS);
    assert_eq!(e.len(), 1, "{e:?}");
    assert!(e[0].contains("use con *"));
    let _ = fs::remove_dir_all(raiz);
}

#[test]
fn un_modulo_sin_archivo_de_consultas_en_una_capa_no_pasa_en_silencio() {
    let raiz = modulos_de_mentira("sin-inbound", "pub fn ver() {}", false);
    let e = revisar_consultas(&raiz, &VENTAS);
    assert_eq!(
        e,
        vec!["ventas/inbound: no hay archivo de consultas (consultas.rs o lectura.rs)"]
    );
    let _ = fs::remove_dir_all(raiz);
}

// ---- Spec 012: archivos, ia y publicaciones ----

/// Lo que no puede nombrar una consulta del módulo `modulo` de [`MODULOS_CQRS`].
fn prohibidos_de(modulo: &str) -> &'static [&'static str] {
    MODULOS_CQRS
        .iter()
        .find(|r| r.modulo == modulo)
        .expect("el módulo debe estar en MODULOS_CQRS")
        .prohibidos
}

#[test]
fn los_tres_modulos_del_agente_estan_en_la_lista_de_cqrs() {
    for modulo in ["archivos", "ia", "publicaciones", "studios"] {
        assert!(!prohibidos_de(modulo).is_empty(), "{modulo}");
    }
}

#[test]
fn una_consulta_de_cada_modulo_nuevo_que_nombra_su_entidad_o_un_puerto_de_escritura_se_detecta() {
    let casos = [
        (
            "archivos",
            "use x::{NuevoArchivo, GuardarRegistro};\nfn ver() { let _: Archivo = todo(); }",
            3,
        ),
        (
            "ia",
            "use x::{NuevoTrabajo, GuardarTrabajo};\nfn ver() { let _: Conexion = todo(); let _ = Ruta::nueva(); }",
            4,
        ),
        (
            "publicaciones",
            "use x::{PublicacionNueva, DejarPorAprobar, GuardarPublicacion};\nfn ver() { let _: Publicacion = todo(); }",
            4,
        ),
        (
            "studios",
            "use x::{NuevaRevision, GuardarPerfil, EscribirProducciones};\nfn ver() { let _: Produccion = todo(); let _: Material = todo(); }",
            5,
        ),
    ];
    for (modulo, fuente, esperadas) in casos {
        let e = escrituras_en_consultas("consultas.rs", fuente, prohibidos_de(modulo));
        assert_eq!(e.len(), esperadas, "{modulo}: {e:?}");
    }
}

#[test]
fn las_vistas_y_los_puertos_de_lectura_de_los_modulos_nuevos_no_se_marcan() {
    let lecturas = [
        (
            "archivos",
            "use x::{ArchivoId, ArchivoVista, LeerRegistro, LeerBytes};",
        ),
        (
            "ia",
            "use x::{ConexionVista, RutaVista, LeerRutas, LeerBiblioteca, TrabajoTomado};",
        ),
        (
            "publicaciones",
            "use x::{PublicacionVista, ResumenPublicacion, PublicacionId, LeerPublicaciones, ConsultasPublicaciones};",
        ),
        (
            "studios",
            "use x::{ProduccionVista, ResumenProduccion, MaterialVista, PerfilVista, LeerProducciones, LeerMateriales, LeerPerfiles, ConsultasStudios};",
        ),
    ];
    for (modulo, fuente) in lecturas {
        let e = escrituras_en_consultas("consultas.rs", fuente, prohibidos_de(modulo));
        assert!(e.is_empty(), "{modulo}: {e:?}");
    }
}

/// Una carpeta `modules/` de mentira con un módulo `nombre` que solo tiene `application` y `outbound` (sin `inbound`).
fn modulo_sin_entrada(nombre: &str, sufijo: &str, con_outbound: bool) -> PathBuf {
    let raiz = std::env::temp_dir().join(format!("crm-arq-sin-entrada-{}-{sufijo}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    let capas = if con_outbound {
        vec![("application", "consultas.rs"), ("outbound", "lectura.rs")]
    } else {
        vec![("application", "consultas.rs")]
    };
    for (capa, archivo) in capas {
        let src = raiz.join(nombre).join(capa).join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join(archivo), "pub fn ver() {}").unwrap();
    }
    raiz
}

#[test]
fn un_modulo_sin_entrada_http_no_necesita_consultas_en_inbound_pero_si_en_las_otras_capas() {
    let sin_entrada = SIN_ENTRADA_HTTP[0];
    let regla = [ReglasModulo {
        modulo: sin_entrada,
        prohibidos: &["Venta"],
    }];
    let completo = modulo_sin_entrada(sin_entrada, "completo", true);
    assert!(revisar_consultas(&completo, &regla).is_empty());
    // Sin outbound sí falla: solo `inbound` se perdona.
    let incompleto = modulo_sin_entrada(sin_entrada, "incompleto", false);
    assert_eq!(
        revisar_consultas(&incompleto, &regla),
        vec![format!(
            "{sin_entrada}/outbound: no hay archivo de consultas (consultas.rs o lectura.rs)"
        )]
    );
    // Un módulo que no está en la lista de sin entrada sigue necesitando su `inbound`.
    let ventas = modulo_sin_entrada("ventas", "ventas", true);
    assert_eq!(
        revisar_consultas(&ventas, &VENTAS),
        vec!["ventas/inbound: no hay archivo de consultas (consultas.rs o lectura.rs)"]
    );
    let _ = (
        fs::remove_dir_all(completo),
        fs::remove_dir_all(incompleto),
        fs::remove_dir_all(ventas),
    );
}

#[test]
fn solo_archivos_esta_exento_de_inbound_y_publicaciones_e_ia_si_lo_tienen() {
    // `eventos` salió de la lista al ganar sus rutas HTTP (spec 020, T6): la regla vuelve a exigirle su archivo de consultas.
    assert_eq!(SIN_ENTRADA_HTTP, ["archivos"]);
    assert!(modulos().join("publicaciones/inbound/src/consultas.rs").is_file());
    // Spec 025: ia ganó las rutas de documentos y con ellas su archivo de consultas en inbound.
    assert!(modulos().join("ia/inbound/src/consultas.rs").is_file());
}

#[test]
fn una_consulta_de_documentos_que_usa_un_dato_de_alta_o_un_puerto_de_escritura_se_detecta() {
    // Aceptación: 025-R16
    // Spec 025: el lado de consultas de los documentos no puede nombrar lo que se usa para escribir.
    let ia = MODULOS_CQRS.iter().find(|r| r.modulo == "ia").unwrap().prohibidos;
    let fuente = "use x::{GuardarDocumento, LeerDocumentos};\nfn ver() {\n    let n: NuevoDocumento = todo();\n    let l: LotePendiente = todo();\n}";
    let e = escrituras_en_consultas("ia/outbound/src/documentos/lectura.rs", fuente, ia);
    assert_eq!(e.len(), 3, "{e:?}");
    assert!(
        escrituras_en_consultas(
            "ia/outbound/src/documentos/lectura.rs",
            "fn ver(d: DocumentoVista) {}",
            ia
        )
        .is_empty()
    );
}
