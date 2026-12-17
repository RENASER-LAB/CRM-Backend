//! El `Correo` de usuarios, de notificaciones y de contactos decide igual (issue #23). El tipo está repetido a propósito: un dominio
//! no depende del de otro y el dueño aún no lo sube a `kernel`. Esta batería es lo que impide que las tres copias se separen: si
//! una acepta o rechaza distinto, o lo normaliza distinto, la prueba falla. Es una prueba de `apps/api` porque es la raíz de
//! composición, la única que puede ver los tres dominios. Sin base ni red.
#![allow(clippy::unwrap_used)]

use contactos_domain::Correo as DeContactos;
use notificaciones_domain::Correo as DeNotificaciones;
use usuarios_domain::Correo as DeUsuarios;

/// Lo que cada módulo hace con un texto: el correo normalizado si lo acepta, `None` si lo rechaza. En el orden usuarios,
/// notificaciones, contactos.
fn decisiones(texto: &str) -> [Option<String>; 3] {
    [
        DeUsuarios::nuevo(texto).ok().map(|c| c.como_texto().to_owned()),
        DeNotificaciones::nuevo(texto)
            .ok()
            .map(|c| c.como_texto().to_owned()),
        DeContactos::nuevo(texto).ok().map(|c| c.como_texto().to_owned()),
    ]
}

/// Los tres deben dar la misma respuesta. Devuelve la de todos para que quien llama compruebe cuál es.
fn igual_en_los_tres(texto: &str) -> Option<String> {
    let [usuarios, notificaciones, contactos] = decisiones(texto);
    assert_eq!(
        usuarios, notificaciones,
        "usuarios y notificaciones difieren con {texto:?}"
    );
    assert_eq!(usuarios, contactos, "usuarios y contactos difieren con {texto:?}");
    usuarios
}

#[test]
fn los_tres_aceptan_y_normalizan_igual_los_correos_validos() {
    // Aceptación: 001-R7
    for (texto, normalizado) in [
        ("rosa@renaser.pe", "rosa@renaser.pe"),
        ("  Rosa.Quispe@Renaser.PE  ", "rosa.quispe@renaser.pe"),
        (
            "rosa+etiqueta@sub.renaser.com.pe",
            "rosa+etiqueta@sub.renaser.com.pe",
        ),
        ("a@b.c", "a@b.c"),
        ("rosa@renaser.pe\r\n", "rosa@renaser.pe"),
        ("José@Renaser.PE", "josé@renaser.pe"),
    ] {
        assert_eq!(
            igual_en_los_tres(texto).as_deref(),
            Some(normalizado),
            "{texto:?}"
        );
    }
    // El largo máximo (254) entra y uno más, no.
    let en_el_limite = format!("{}@renaser.pe", "a".repeat(254 - "@renaser.pe".len()));
    assert_eq!(en_el_limite.len(), 254);
    assert!(igual_en_los_tres(&en_el_limite).is_some());
    assert!(igual_en_los_tres(&format!("a{en_el_limite}")).is_none());
}

#[test]
fn los_tres_rechazan_igual_los_correos_invalidos_y_los_de_control() {
    // Aceptación: 001-R7
    // Seguridad: un carácter de control en el correo no entra por ningún módulo (podría colarse en una cabecera de correo).
    for malo in [
        "",
        "   ",
        "rosa",
        "@renaser.pe",
        "rosa@",
        "rosa@renaser",
        "ro sa@renaser.pe",
        "rosa@ren aser.pe",
        "a@b@c.pe",
        "rosa@.pe",
        "rosa@renaser.",
        "rosa@renaser.pe\r\nBcc: otro@x.pe",
        "rosa\tx@renaser.pe",
        "rosa\u{0}@renaser.pe",
        "rosa@renaser.pe\u{0}",
        "ro\u{1b}sa@renaser.pe",
        "rosa\u{7f}@renaser.pe",
        "rosa@renaser\u{9c}.pe",
        "rosa\u{85}@renaser.pe",
    ] {
        assert_eq!(
            igual_en_los_tres(malo),
            None,
            "{malo:?} debería fallar en los tres"
        );
    }
}

#[test]
fn los_tres_deciden_igual_con_cada_caracter_del_plano_basico() {
    // Aceptación: 001-R7
    // Un carácter en cada lugar del correo, uno por uno: si una copia cambia lo que admite, esta prueba la delata sin que nadie
    // tenga que adivinar cuál carácter faltaba en la lista de arriba.
    for punto in (0..=0xFFFFu32).filter_map(char::from_u32) {
        for texto in [
            format!("ro{punto}sa@renaser.pe"),
            format!("rosa@ren{punto}aser.pe"),
            format!("rosa@renaser.pe{punto}"),
        ] {
            let respuesta = igual_en_los_tres(&texto);
            // Los controles que son espacio (\t, \n…) al final se recortan, como cualquier espacio; los demás no pasan nunca.
            if punto.is_control() && !punto.is_whitespace() {
                assert_eq!(
                    respuesta, None,
                    "el control {punto:?} no debería pasar en {texto:?}"
                );
            }
        }
    }
}
