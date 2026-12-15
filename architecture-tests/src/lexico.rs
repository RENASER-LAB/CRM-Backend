//! Separa un fuente de Rust en su código y sus textos, sin comentarios. Lo usa [`crate::cqrs`] para buscar nombres en el
//! código y SQL en los textos sin confundirlos.

/// Un fuente de Rust separado en sus dos mitades, con las mismas líneas y columnas que el original: lo demás se rellena
/// con espacios.
pub struct Separado {
    /// El código: sin comentarios y con los textos vaciados.
    pub codigo: String,
    /// El contenido de los textos (donde vive el SQL): sin código y sin comentarios.
    pub textos: String,
}

/// En qué parte de un fuente está el lector.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Zona {
    Codigo,
    Texto,
    /// Un texto crudo `r#"…"#` con tantos `#`.
    TextoCrudo(usize),
    Linea,
    Bloque,
}

/// Cuántos caracteres mide un literal de carácter que empieza en `i` (`'x'`, `'"'`, `'\n'`, `'\''`, `'\u{1F600}'`), o
/// `None` si no es uno (por ejemplo, un `'a` de lifetime).
fn largo_de_caracter(c: &[char], i: usize) -> Option<usize> {
    match (c.get(i + 1), c.get(i + 2)) {
        (Some('\\'), _) => c
            .get(i + 3..)
            .and_then(|resto| resto.iter().position(|x| *x == '\'').map(|p| p + 4)),
        (Some(c1), Some('\'')) if *c1 != '\'' => Some(3),
        _ => None,
    }
}

/// Si en `i` empieza un texto crudo (`r"`, `r#"`, `br##"`…), cuántos `#` tiene y cuántos caracteres mide su apertura.
fn apertura_cruda(c: &[char], i: usize) -> Option<(usize, usize)> {
    let antes_es_palabra = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
    let inicio = if c[i] == 'b' && c.get(i + 1) == Some(&'r') {
        i + 1
    } else {
        i
    };
    let hashes = c[inicio + 1..].iter().take_while(|x| **x == '#').count();
    (c[inicio] == 'r' && !antes_es_palabra && c.get(inicio + 1 + hashes) == Some(&'"'))
        .then_some((hashes, inicio + 2 + hashes - i))
}

/// Separa el código de los textos y quita los comentarios (`//` y `/* */`). Entiende los textos con escapes, los textos
/// crudos y los literales de carácter (un `'"'` no abre un texto).
pub fn separar(fuente: &str) -> Separado {
    let c: Vec<char> = fuente.chars().collect();
    let (mut codigo, mut textos) = (String::new(), String::new());
    let (mut i, mut zona) = (0, Zona::Codigo);
    // Escribe `n` caracteres desde `i`: a la mitad que corresponde el que diga `a_codigo`, y espacio a la otra.
    let mut volcar = |c: &[char], i: usize, n: usize, en_codigo: bool, en_texto: bool| {
        c[i..i + n].iter().for_each(|x| {
            let salto = *x == '\n';
            codigo.push(if en_codigo || salto { *x } else { ' ' });
            textos.push(if en_texto || salto { *x } else { ' ' });
        });
    };
    while i < c.len() {
        let siguiente = c.get(i + 1).copied();
        let (n, nueva) = match zona {
            Zona::Codigo => match (c[i], siguiente) {
                ('/', Some('/')) => (2, Zona::Linea),
                ('/', Some('*')) => (2, Zona::Bloque),
                ('"', _) => (1, Zona::Texto),
                ('\'', _) => match largo_de_caracter(&c, i) {
                    Some(n) => {
                        volcar(&c, i, n, true, false);
                        i += n;
                        continue;
                    }
                    None => (1, Zona::Codigo),
                },
                ('r' | 'b', _) => match apertura_cruda(&c, i) {
                    Some((hashes, n)) => (n, Zona::TextoCrudo(hashes)),
                    None => (1, Zona::Codigo),
                },
                _ => (1, Zona::Codigo),
            },
            Zona::Texto => match (c[i], siguiente) {
                ('\\', Some(_)) => (2, Zona::Texto),
                ('"', _) => (1, Zona::Codigo),
                _ => (1, Zona::Texto),
            },
            Zona::TextoCrudo(h) => {
                let cierra = c[i] == '"' && c[i + 1..].iter().take_while(|x| **x == '#').count() >= h;
                if cierra { (1 + h, Zona::Codigo) } else { (1, zona) }
            }
            Zona::Linea => (1, if c[i] == '\n' { Zona::Codigo } else { Zona::Linea }),
            Zona::Bloque => match (c[i], siguiente) {
                ('*', Some('/')) => (2, Zona::Codigo),
                _ => (1, Zona::Bloque),
            },
        };
        let n = n.min(c.len() - i);
        let (en_codigo, en_texto) = match (zona, nueva) {
            (Zona::Codigo, Zona::Codigo) => (true, false),
            (Zona::Texto | Zona::TextoCrudo(_), Zona::Texto | Zona::TextoCrudo(_)) => (false, true),
            _ => (false, false),
        };
        volcar(&c, i, n, en_codigo, en_texto);
        i += n;
        zona = nueva;
    }
    Separado { codigo, textos }
}
