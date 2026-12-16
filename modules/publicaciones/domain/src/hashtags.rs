//! Hashtags de una publicación: normalizados como `fixTags` de n8n (`build_workflows.py:307-322`) y cortados al tope
//! de la [`ReglaRed`] que llega de fuera. n8n los cortaba en 10 (carrusel), 5, 3 o 15 según formato y red, fijos en el
//! código; aquí el tope lo decide cada cliente.

use crate::aviso::Aviso;
use crate::red::ReglaRed;
use crate::texto::largo;

/// Un hashtag válido: empieza con `#`, sin tildes ni signos, con al menos dos caracteres después. Si existe, es válido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hashtag(String);

/// Quita la tilde de las vocales y de la «ü» (el mapa `ACC` de n8n, `:310`). La «ñ» se conserva.
fn sin_tilde(c: char) -> char {
    match c {
        'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ó' => 'o',
        'ú' | 'ü' => 'u',
        'Á' => 'A',
        'É' => 'E',
        'Í' => 'I',
        'Ó' => 'O',
        'Ú' | 'Ü' => 'U',
        otro => otro,
    }
}

impl Hashtag {
    /// `normTag` y el filtro de `fixTags` (`:311-316`): sin tildes (Instagram trata `#Gestión` y `#Gestion` como
    /// etiquetas distintas), solo letras, números y guion bajo, y `#` al inicio. Devuelve `None` si queda con menos
    /// de dos caracteres después del `#`.
    pub fn normalizar(texto: &str) -> Option<Self> {
        let cuerpo: String = texto
            .chars()
            .map(sin_tilde)
            .filter(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let hashtag = format!("#{cuerpo}");
        (largo(&hashtag) > 2).then_some(Self(hashtag))
    }

    /// El hashtag con su `#`, tal como se guarda y se publica.
    pub fn como_texto(&self) -> &str {
        &self.0
    }
}

/// Lista de hashtags ya normalizados, sin repetidos (sin distinguir mayúsculas) y en orden.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hashtags(Vec<Hashtag>);

impl Hashtags {
    pub fn iter(&self) -> std::slice::Iter<'_, Hashtag> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Todos en una línea separados por un espacio, como van al final del caption (`:354`).
    pub fn como_texto(&self) -> String {
        self.0
            .iter()
            .map(Hashtag::como_texto)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Aviso si quedaron menos de los esperados (`:2461`, `:2488`: «se esperaban 10 hashtags y quedaron N»). Quien
    /// llama decide `esperados`, normalmente el tope de la [`ReglaRed`].
    pub fn aviso_de_cantidad(&self, esperados: usize) -> Option<Aviso> {
        (self.0.len() != esperados).then_some(Aviso::HashtagsIncompletos {
            esperados,
            quedaron: self.0.len(),
        })
    }

    /// `forPlatform` de n8n (`:331-335`), que se aplica a Facebook: suma los del banco de la marca sin repetir (el
    /// repetido conserva su lugar y toma el valor de la última aparición, como el `Map` de JavaScript) y deja
    /// `max(los que ya había, minimo)`, sin pasar nunca el tope de la [`ReglaRed`] que eligió el cliente. Sin banco
    /// devuelve los mismos. `minimo` es `facebook_hashtags` (3 por defecto en n8n).
    pub fn completar_con_banco<S: AsRef<str>>(&self, banco: &[S], minimo: usize, regla: &ReglaRed) -> Self {
        let del_banco: Vec<Hashtag> = banco
            .iter()
            .filter_map(|h| Hashtag::normalizar(h.as_ref()))
            .collect();
        if del_banco.is_empty() {
            return self.clone();
        }
        let mut unidos: Vec<Hashtag> = Vec::new();
        for h in self.0.iter().cloned().chain(del_banco) {
            let clave = h.0.to_lowercase();
            match unidos.iter_mut().find(|u| u.0.to_lowercase() == clave) {
                Some(existente) => *existente = h,
                None => unidos.push(h),
            }
        }
        unidos.truncate(self.0.len().max(minimo).min(regla.max_hashtags()));
        Self(unidos)
    }
}

/// `fixTags` (`:312-320`): pone primero el hashtag de la marca (si hay), luego los del modelo; normaliza cada uno,
/// descarta los inválidos y los repetidos (sin distinguir mayúsculas) y corta en `regla.max_hashtags()`. Lo usan el
/// parseo del carrusel, de la imagen y del flyer antes de guardar `publicacion_hashtags`.
pub fn normalizar_hashtags<S: AsRef<str>>(
    marca: Option<&str>,
    del_modelo: &[S],
    regla: &ReglaRed,
) -> Hashtags {
    let mut vistos: Vec<String> = Vec::new();
    let mut salida: Vec<Hashtag> = Vec::new();
    let candidatos = marca.into_iter().chain(del_modelo.iter().map(AsRef::as_ref));
    for texto in candidatos {
        let Some(h) = Hashtag::normalizar(texto) else {
            continue;
        };
        let clave = h.0.to_lowercase();
        if !vistos.contains(&clave) {
            vistos.push(clave);
            salida.push(h);
        }
    }
    salida.truncate(regla.max_hashtags());
    Hashtags(salida)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::red::Plataforma;

    fn regla(max: usize) -> ReglaRed {
        ReglaRed::nueva(Plataforma::Instagram, max, 2200).unwrap()
    }

    fn textos(h: &Hashtags) -> Vec<&str> {
        h.iter().map(Hashtag::como_texto).collect()
    }

    #[test]
    fn quita_tildes_y_signos_y_antepone_la_almohadilla() {
        assert_eq!(Hashtag::normalizar("#Gestión").unwrap().como_texto(), "#Gestion");
        assert_eq!(
            Hashtag::normalizar("Liderazgo 2026").unwrap().como_texto(),
            "#Liderazgo2026"
        );
        assert_eq!(Hashtag::normalizar("Pingüino").unwrap().como_texto(), "#Pinguino");
        assert_eq!(
            Hashtag::normalizar("#Contabilidad_Pyme!").unwrap().como_texto(),
            "#Contabilidad_Pyme"
        );
    }

    #[test]
    fn conserva_la_enie() {
        assert_eq!(Hashtag::normalizar("#Año").unwrap().como_texto(), "#Año");
    }

    #[test]
    fn descarta_los_que_quedan_con_menos_de_dos_caracteres() {
        assert!(Hashtag::normalizar("#a").is_none());
        assert!(Hashtag::normalizar("#").is_none());
        assert!(Hashtag::normalizar("¡!").is_none());
        assert!(Hashtag::normalizar("#ab").is_some());
    }

    #[test]
    fn la_marca_va_primero_sin_duplicados_ni_tildes() {
        let lista = [
            "#Gestión",
            "#gestion",
            "#escuelarenaser",
            "Finanzas",
            "#Finanzas",
            "#x",
        ];
        let h = normalizar_hashtags(Some("#EscuelaRenaser"), &lista, &regla(10));
        assert_eq!(textos(&h), vec!["#EscuelaRenaser", "#Gestion", "#Finanzas"]);
    }

    #[test]
    fn sin_hashtag_de_marca_solo_van_los_del_modelo() {
        let h = normalizar_hashtags(None, &["#Ventas", "Marketing"], &regla(10));
        assert_eq!(textos(&h), vec!["#Ventas", "#Marketing"]);
    }

    #[test]
    fn corta_en_el_tope_de_la_regla_de_cada_cliente() {
        let lista = ["#a1", "#b2", "#c3", "#d4", "#e5", "#f6"];
        assert_eq!(normalizar_hashtags(Some("#Marca"), &lista, &regla(3)).len(), 3);
        assert_eq!(normalizar_hashtags(Some("#Marca"), &lista, &regla(5)).len(), 5);
        assert_eq!(normalizar_hashtags(Some("#Marca"), &lista, &regla(20)).len(), 7);
    }

    #[test]
    fn con_tope_cero_no_queda_ninguno_ni_el_de_la_marca() {
        assert!(normalizar_hashtags(Some("#Marca"), &["#Uno"], &regla(0)).is_empty());
    }

    #[test]
    fn la_marca_cuenta_dentro_del_tope() {
        let h = normalizar_hashtags(Some("#Marca"), &["#Uno", "#Dos"], &regla(2));
        assert_eq!(textos(&h), vec!["#Marca", "#Uno"]);
    }

    #[test]
    fn avisa_si_quedaron_menos_de_los_esperados() {
        let h = normalizar_hashtags(Some("#Marca"), &["#Uno"], &regla(10));
        assert_eq!(
            h.aviso_de_cantidad(10),
            Some(Aviso::HashtagsIncompletos {
                esperados: 10,
                quedaron: 2
            })
        );
        assert_eq!(h.aviso_de_cantidad(2), None);
    }

    #[test]
    fn como_texto_los_junta_con_espacios() {
        let h = normalizar_hashtags(None, &["#Uno", "#Dos"], &regla(5));
        assert_eq!(h.como_texto(), "#Uno #Dos");
    }

    #[test]
    fn facebook_se_completa_con_el_banco_hasta_el_minimo() {
        let base = normalizar_hashtags(Some("#Marca"), &["#Uno"], &regla(15));
        let h = base.completar_con_banco(&["#Dos", "#Tres", "#Cuatro"], 3, &regla(15));
        assert_eq!(textos(&h), vec!["#Marca", "#Uno", "#Dos"]);
    }

    #[test]
    fn el_banco_no_recorta_lo_que_ya_habia() {
        let base = normalizar_hashtags(None, &["#Uno", "#Dos", "#Tres", "#Cuatro"], &regla(15));
        let h = base.completar_con_banco(&["#Cinco"], 3, &regla(15));
        assert_eq!(h.len(), 4);
    }

    #[test]
    fn sin_banco_queda_igual_y_el_repetido_toma_el_valor_del_banco() {
        let base = normalizar_hashtags(None, &["#gestion"], &regla(15));
        assert_eq!(base.completar_con_banco::<&str>(&[], 3, &regla(15)), base);
        let h = base.completar_con_banco(&["#Gestion", "#Otro"], 3, &regla(15));
        assert_eq!(textos(&h), vec!["#Gestion", "#Otro"]);
    }

    #[test]
    fn el_banco_nunca_pasa_el_tope_del_cliente() {
        let base = normalizar_hashtags(Some("#Marca"), &["#Uno"], &regla(15));
        let h = base.completar_con_banco(&["#Dos", "#Tres", "#Cuatro"], 5, &regla(3));
        assert_eq!(textos(&h), vec!["#Marca", "#Uno", "#Dos"]);
    }
}
