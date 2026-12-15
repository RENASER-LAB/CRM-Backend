//! CQRS ligero: el código de consultas no escribe. Aplica la regla a los archivos reales y comprueba, con fuentes y
//! carpetas de mentira, que una violación sí se detecta y que cada excepción sigue haciendo falta.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use architecture_tests::{
    EXCEPCIONES_CQRS, Excepcion, MODULOS_CQRS, ReglasModulo, escrituras_en_consultas, revisar_consultas,
    sin_comentarios,
};
use std::fs;
use std::path::{Path, PathBuf};

/// La carpeta `modules/` del workspace.
fn modulos() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules")
}

const EMPRESAS: &[&str] = MODULOS_CQRS[0].prohibidos;

#[test]
fn las_consultas_de_empresas_y_usuarios_no_escriben() {
    let errores = revisar_consultas(&modulos(), &MODULOS_CQRS, &EXCEPCIONES_CQRS);
    assert!(errores.is_empty(), "violaciones:\n{}", errores.join("\n"));
}

#[test]
fn cada_excepcion_sigue_haciendo_falta_y_tiene_motivo() {
    for e in &EXCEPCIONES_CQRS {
        assert!(
            !e.motivo.is_empty(),
            "{}: la excepción no dice por qué",
            e.archivo
        );
        let fuente = fs::read_to_string(modulos().join(e.archivo)).unwrap();
        let sin_excepcion = escrituras_en_consultas(e.archivo, &fuente, &[], &[]);
        assert!(
            sin_excepcion.iter().any(|l| l.contains(e.palabra)),
            "{} ya no usa {}: se quita la excepción",
            e.archivo,
            e.palabra
        );
    }
}

#[test]
fn una_consulta_que_importa_un_puerto_de_escritura_se_detecta() {
    let fuente = "use crate::ports::outbound::{GuardarEmpresa, LeerEmpresas};";
    let e = escrituras_en_consultas("consultas.rs", fuente, EMPRESAS, &[]);
    assert_eq!(
        e,
        vec!["consultas.rs:1: GuardarEmpresa (puerto, servicio o adaptador de escritura)"]
    );
}

#[test]
fn una_consulta_que_usa_la_entidad_o_un_dato_de_alta_se_detecta() {
    let fuente = "fn ver() {\n    let e = Empresa::reconstruir();\n    let n: NuevaEmpresa = todo();\n}";
    let e = escrituras_en_consultas("consultas.rs", fuente, EMPRESAS, &[]);
    assert_eq!(
        e,
        vec![
            "consultas.rs:2: Empresa (entidad o tipo de escritura del módulo)",
            "consultas.rs:3: NuevaEmpresa (entidad o tipo de escritura del módulo)",
        ]
    );
}

#[test]
fn una_consulta_con_sql_que_escribe_se_detecta_en_mayusculas_o_minusculas() {
    let fuente =
        "let a = \"INSERT INTO x VALUES (1)\";\nlet b = \"update x set y = 1\";\nlet c = \"DELETE FROM x\";";
    let e = escrituras_en_consultas("lectura.rs", fuente, &[], &[]);
    assert_eq!(e.len(), 3, "{e:?}");
    assert!(e.iter().all(|l| l.contains("SQL que escribe")));
}

#[test]
fn una_consulta_que_usa_servicios_o_adaptadores_de_comandos_se_detecta() {
    let fuente = "use x::ComandosEmpresas;\nuse y::EscrituraEmpresasPg;\nuse crate::escritura::Algo;";
    let e = escrituras_en_consultas("consultas.rs", fuente, &[], &[]);
    assert_eq!(e.len(), 3, "{e:?}");
}

#[test]
fn leer_y_los_nombres_parecidos_no_se_marcan() {
    let fuente = "// Guardar, INSERT y Empresa en un comentario no cuentan.\n/* UPDATE */\n\
                  use x::{EmpresaVista, LeerEmpresas, EstadoEmpresa, ConsultasEmpresas};\n\
                  let sql = \"SELECT id FROM empresas.empresas WHERE id = $1 // no es un comentario\";";
    assert!(escrituras_en_consultas("consultas.rs", fuente, EMPRESAS, &[]).is_empty());
}

#[test]
fn una_excepcion_deja_pasar_solo_su_palabra() {
    let fuente = "let a = \"INSERT INTO x\";\nlet b = \"DELETE FROM x\";";
    let e = escrituras_en_consultas("lectura.rs", fuente, &[], &["INSERT"]);
    assert_eq!(e, vec!["lectura.rs:2: DELETE (SQL que escribe)"]);
}

#[test]
fn quitar_comentarios_no_mueve_las_lineas_ni_toca_los_textos() {
    let s = sin_comentarios("a // uno\n/* dos\ntres */ b \"// x\"\n");
    assert_eq!(s.lines().count(), 3);
    assert!(s.contains("\"// x\"") && !s.contains("uno") && !s.contains("tres"));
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
    assert!(revisar_consultas(&limpia, &VENTAS, &[]).is_empty());

    let sucia = modulos_de_mentira(
        "sucia",
        "use x::GuardarVenta;\nfn ver() { let _ = Venta::nueva(); }",
        true,
    );
    let e = revisar_consultas(&sucia, &VENTAS, &[]);
    assert_eq!(e.len(), 2, "{e:?}");
    assert!(e[0].starts_with("ventas/application/src/consultas.rs:1: GuardarVenta"));
    assert!(e[1].starts_with("ventas/application/src/consultas.rs:2: Venta"));
    let _ = (fs::remove_dir_all(limpia), fs::remove_dir_all(sucia));
}

#[test]
fn en_una_carpeta_de_mentira_la_excepcion_solo_vale_para_su_archivo_y_palabra() {
    let raiz = modulos_de_mentira("excepcion", "fn ver() { let _ = \"INSERT INTO x\"; }", true);
    let excepcion = [Excepcion {
        archivo: "ventas/application/src/consultas.rs",
        palabra: "INSERT",
        motivo: "prueba",
    }];
    assert!(revisar_consultas(&raiz, &VENTAS, &excepcion).is_empty());
    assert_eq!(revisar_consultas(&raiz, &VENTAS, &[]).len(), 1);
    let _ = fs::remove_dir_all(raiz);
}

#[test]
fn un_modulo_sin_archivo_de_consultas_en_una_capa_no_pasa_en_silencio() {
    let raiz = modulos_de_mentira("sin-inbound", "pub fn ver() {}", false);
    let e = revisar_consultas(&raiz, &VENTAS, &[]);
    assert_eq!(
        e,
        vec!["ventas/inbound: no hay archivo de consultas (consultas.rs o lectura.rs)"]
    );
    let _ = fs::remove_dir_all(raiz);
}
