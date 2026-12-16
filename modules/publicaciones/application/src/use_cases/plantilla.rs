//! Rellena los prompts de imagen, que traen huecos `{{nombre}}` (los de `N8NPublicaciones/prompts`). Los huecos que el
//! arnés no llena se borran, para que el modelo no vea llaves sueltas. Lo usan los formatos de `producir` al armar el
//! prompt de cada lámina, del post y del flyer.

/// Reemplaza cada `{{clave}}` por su valor y borra los huecos que quedan sin valor. Una pasada, de izquierda a derecha:
/// un valor que trae `{{…}}` no se vuelve a interpretar.
pub(super) fn rellenar(plantilla: &str, valores: &[(&str, &str)]) -> String {
    let mut salida = String::with_capacity(plantilla.len());
    let mut resto = plantilla;
    while let Some(inicio) = resto.find("{{") {
        salida.push_str(&resto[..inicio]);
        let despues = &resto[inicio + 2..];
        let Some(fin) = despues.find("}}") else {
            salida.push_str(&resto[inicio..]);
            return limpiar(salida);
        };
        let clave = despues[..fin].trim();
        if let Some((_, valor)) = valores.iter().find(|(k, _)| *k == clave) {
            salida.push_str(valor);
        }
        resto = &despues[fin + 2..];
    }
    salida.push_str(resto);
    limpiar(salida)
}

/// Quita las líneas en blanco (los prompts de imagen no las usan: las deja un hueco vacío) y los espacios del final.
fn limpiar(texto: String) -> String {
    texto
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reemplaza_los_huecos_con_su_valor() {
        assert_eq!(
            rellenar("Lámina {{n}}/{{total}}", &[("n", "2"), ("total", "5")]),
            "Lámina 2/5"
        );
    }

    #[test]
    fn un_hueco_sin_valor_se_borra_y_no_deja_lineas_vacias() {
        let t = rellenar("Uno\n{{fix_block}}\nDos", &[]);
        assert_eq!(t, "Uno\nDos");
    }

    #[test]
    fn un_valor_con_llaves_no_se_vuelve_a_interpretar() {
        assert_eq!(rellenar("{{a}}", &[("a", "{{b}}"), ("b", "X")]), "{{b}}");
    }

    #[test]
    fn un_hueco_sin_cerrar_se_deja_tal_cual() {
        assert_eq!(rellenar("Hola {{n", &[("n", "1")]), "Hola {{n");
    }
}
