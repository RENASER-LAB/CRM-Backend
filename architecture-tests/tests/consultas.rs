//! CQRS ligero: el código de consultas no escribe. Aplica la regla a los archivos reales y comprueba, con fuentes y
//! carpetas de mentira, que una violación sí se detecta y que lo parecido no se marca.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use architecture_tests::cqrs::{
    MODULOS_CQRS, ReglasModulo, escrituras_en_consultas, revisar_consultas, separar,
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
fn las_consultas_de_empresas_usuarios_contactos_y_seguimiento_no_escriben() {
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
