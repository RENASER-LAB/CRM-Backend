//! Lo que el Administrador da de alta y edita (`chats:administrar`, decisión D8): los números de WhatsApp, las plantillas y las
//! respuestas rápidas. Son datos ya validados: el caso de uso los arma en la frontera y el adaptador de salida los guarda sin
//! volver a decidir nada. Editar es parcial: lo que no viene no cambia, y lo que puede quedar vacío (marca, responsable,
//! `client_id`) distingue «no vino» (`None`) de «vino vacío» (`Some(None)`).

use crate::error::ErrorDato;
use crate::estados::{CategoriaDePlantilla, EstadoMeta};
use crate::valores::{
    ClienteDeBot, CuerpoDePlantilla, IdiomaDePlantilla, NombreDeLinea, NombreDePlantilla, TelefonoDeLinea,
    TextoDeRespuesta, TituloDeRespuesta, UsoDeLinea,
};
use kernel::{CanalId, UsuarioId};
use uuid::Uuid;

/// Cuántos usos tiene un número como máximo.
pub const MAXIMO_USOS: usize = 10;

/// Valida y quita los repetidos de la lista de usos (sin distinguir mayúsculas), conservando el orden. Más de [`MAXIMO_USOS`]
/// es un dato inválido.
fn usos_validos(usos: &[String]) -> Result<Vec<UsoDeLinea>, ErrorDato> {
    let mut vistos = Vec::new();
    let mut lista = Vec::new();
    for u in usos {
        let uso = UsoDeLinea::nuevo(u)?;
        let clave = uso.como_texto().to_lowercase();
        if !vistos.contains(&clave) {
            vistos.push(clave);
            lista.push(uso);
        }
    }
    if lista.len() > MAXIMO_USOS {
        return Err(ErrorDato::nuevo(
            "usos",
            format!("un número tiene hasta {MAXIMO_USOS} usos"),
        ));
    }
    Ok(lista)
}

/// Un número de WhatsApp nuevo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaLinea {
    pub nombre: NombreDeLinea,
    pub telefono: TelefonoDeLinea,
    pub marca: Option<Uuid>,
    pub responsable: Option<UsuarioId>,
    pub cliente: Option<ClienteDeBot>,
    pub usos: Vec<UsoDeLinea>,
}

impl NuevaLinea {
    /// Valida cada dato del alta de un número.
    pub fn nuevo(
        nombre: &str,
        telefono: &str,
        marca: Option<Uuid>,
        responsable: Option<UsuarioId>,
        cliente: Option<&str>,
        usos: &[String],
    ) -> Result<Self, ErrorDato> {
        Ok(Self {
            nombre: NombreDeLinea::nuevo(nombre)?,
            telefono: TelefonoDeLinea::nuevo(telefono)?,
            marca,
            responsable,
            cliente: cliente.map(ClienteDeBot::nuevo).transpose()?,
            usos: usos_validos(usos)?,
        })
    }
}

/// Lo que cambia de un número. El teléfono no se edita: otro teléfono es otro número.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CambiosLinea {
    pub nombre: Option<NombreDeLinea>,
    pub marca: Option<Option<Uuid>>,
    pub responsable: Option<Option<UsuarioId>>,
    pub cliente: Option<Option<ClienteDeBot>>,
    pub usos: Option<Vec<UsoDeLinea>>,
}

impl CambiosLinea {
    /// Valida lo que vino. Si no vino nada, no hay nada que cambiar.
    pub fn nuevo(
        nombre: Option<&str>,
        marca: Option<Option<Uuid>>,
        responsable: Option<Option<UsuarioId>>,
        cliente: Option<Option<&str>>,
        usos: Option<&[String]>,
    ) -> Result<Self, ErrorDato> {
        let c = Self {
            nombre: nombre.map(NombreDeLinea::nuevo).transpose()?,
            marca,
            responsable,
            cliente: cliente
                .map(|c| c.map(ClienteDeBot::nuevo).transpose())
                .transpose()?,
            usos: usos.map(usos_validos).transpose()?,
        };
        if c == Self::default() {
            return Err(ErrorDato::nuevo("cambios", "no hay nada que cambiar"));
        }
        Ok(c)
    }
}

/// Una plantilla nueva en un número.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaPlantilla {
    pub linea: CanalId,
    pub nombre: NombreDePlantilla,
    pub idioma: IdiomaDePlantilla,
    pub categoria: CategoriaDePlantilla,
    pub cuerpo: CuerpoDePlantilla,
    pub estado: EstadoMeta,
}

impl NuevaPlantilla {
    /// Valida cada dato. Sin estado, nace `pendiente`: la aprueba admin-plataforma (hasta conectar Meta) o, más adelante, Meta.
    pub fn nuevo(
        linea: CanalId,
        nombre: &str,
        idioma: &str,
        categoria: &str,
        cuerpo: &str,
        estado: Option<&str>,
    ) -> Result<Self, ErrorDato> {
        Ok(Self {
            linea,
            nombre: NombreDePlantilla::nuevo(nombre)?,
            idioma: IdiomaDePlantilla::nuevo(idioma)?,
            categoria: CategoriaDePlantilla::desde_texto(categoria)?,
            cuerpo: CuerpoDePlantilla::nuevo(cuerpo)?,
            estado: estado
                .map(EstadoMeta::desde_texto)
                .transpose()?
                .unwrap_or(EstadoMeta::Pendiente),
        })
    }
}

/// Lo que cambia de una plantilla (el número no cambia).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CambiosPlantilla {
    pub nombre: Option<NombreDePlantilla>,
    pub idioma: Option<IdiomaDePlantilla>,
    pub categoria: Option<CategoriaDePlantilla>,
    pub cuerpo: Option<CuerpoDePlantilla>,
    pub estado: Option<EstadoMeta>,
}

impl CambiosPlantilla {
    /// Valida lo que vino. Si no vino nada, no hay nada que cambiar.
    pub fn nuevo(
        nombre: Option<&str>,
        idioma: Option<&str>,
        categoria: Option<&str>,
        cuerpo: Option<&str>,
        estado: Option<&str>,
    ) -> Result<Self, ErrorDato> {
        let c = Self {
            nombre: nombre.map(NombreDePlantilla::nuevo).transpose()?,
            idioma: idioma.map(IdiomaDePlantilla::nuevo).transpose()?,
            categoria: categoria.map(CategoriaDePlantilla::desde_texto).transpose()?,
            cuerpo: cuerpo.map(CuerpoDePlantilla::nuevo).transpose()?,
            estado: estado.map(EstadoMeta::desde_texto).transpose()?,
        };
        if c == Self::default() {
            return Err(ErrorDato::nuevo("cambios", "no hay nada que cambiar"));
        }
        Ok(c)
    }
}

/// Una respuesta rápida nueva.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NuevaRespuesta {
    pub titulo: TituloDeRespuesta,
    pub texto: TextoDeRespuesta,
}

impl NuevaRespuesta {
    /// Valida el título y el texto.
    pub fn nuevo(titulo: &str, texto: &str) -> Result<Self, ErrorDato> {
        Ok(Self {
            titulo: TituloDeRespuesta::nuevo(titulo)?,
            texto: TextoDeRespuesta::nuevo(texto)?,
        })
    }
}

/// Lo que cambia de una respuesta rápida.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CambiosRespuesta {
    pub titulo: Option<TituloDeRespuesta>,
    pub texto: Option<TextoDeRespuesta>,
}

impl CambiosRespuesta {
    /// Valida lo que vino. Si no vino nada, no hay nada que cambiar.
    pub fn nuevo(titulo: Option<&str>, texto: Option<&str>) -> Result<Self, ErrorDato> {
        let c = Self {
            titulo: titulo.map(TituloDeRespuesta::nuevo).transpose()?,
            texto: texto.map(TextoDeRespuesta::nuevo).transpose()?,
        };
        if c == Self::default() {
            return Err(ErrorDato::nuevo("cambios", "no hay nada que cambiar"));
        }
        Ok(c)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn linea() -> Result<NuevaLinea, ErrorDato> {
        NuevaLinea::nuevo(
            "Eventos",
            "+51987654321",
            None,
            None,
            Some("bot-eventos"),
            &["Eventos".into(), "eventos".into(), "Cursos".into()],
        )
    }

    #[test]
    fn un_numero_nuevo_valida_sus_datos_y_quita_los_usos_repetidos() {
        let l = linea().unwrap();
        assert_eq!(
            l.usos.iter().map(UsoDeLinea::como_texto).collect::<Vec<_>>(),
            ["Eventos", "Cursos"]
        );
        for (nombre, tel, cliente, campo) in [
            ("", "+51987654321", None, "nombre"),
            ("Eventos", "987654321", None, "linea"),
            ("Eventos", "+51987654321", Some("con espacio"), "client_id"),
            ("Eventos", "+51987654321", Some(""), "client_id"),
        ] {
            assert_eq!(
                NuevaLinea::nuevo(nombre, tel, None, None, cliente, &[])
                    .unwrap_err()
                    .campo,
                campo
            );
        }
        let muchos: Vec<String> = (0..=MAXIMO_USOS).map(|i| format!("uso {i}")).collect();
        assert_eq!(
            NuevaLinea::nuevo("A", "+51987654321", None, None, None, &muchos)
                .unwrap_err()
                .campo,
            "usos"
        );
        assert_eq!(
            NuevaLinea::nuevo("A", "+51987654321", None, None, None, &["a\0b".into()])
                .unwrap_err()
                .campo,
            "usos"
        );
    }

    #[test]
    fn editar_exige_algo_y_distingue_no_vino_de_vino_vacio() {
        assert_eq!(
            CambiosLinea::nuevo(None, None, None, None, None)
                .unwrap_err()
                .campo,
            "cambios"
        );
        let c = CambiosLinea::nuevo(None, Some(None), None, Some(None), None).unwrap();
        assert_eq!(
            (c.marca, c.cliente.map(|c| c.is_none())),
            (Some(None), Some(true))
        );
        assert!(c.responsable.is_none(), "lo que no vino no cambia");
        assert_eq!(
            CambiosLinea::nuevo(Some(""), None, None, None, None)
                .unwrap_err()
                .campo,
            "nombre"
        );
    }

    #[test]
    fn la_plantilla_valida_idioma_categoria_estado_y_cuerpo() {
        let ok = |i: &str, c: &str, e: Option<&str>, cuerpo: &str| {
            NuevaPlantilla::nuevo(CanalId::desde(Uuid::nil()), "seguimiento", i, c, cuerpo, e)
        };
        assert_eq!(
            ok("es", "utilidad", None, "Hola").unwrap().estado,
            EstadoMeta::Pendiente
        );
        assert_eq!(
            ok("es_PE", "marketing", Some("aprobada"), "Hola").unwrap().estado,
            EstadoMeta::Aprobada
        );
        for (i, c, e, cuerpo, campo) in [
            ("e", "utilidad", None, "Hola", "idioma"),
            ("es 1", "utilidad", None, "Hola", "idioma"),
            ("es", "ventas", None, "Hola", "categoria"),
            ("es", "utilidad", Some("lista"), "Hola", "estado_meta"),
        ] {
            assert_eq!(ok(i, c, e, cuerpo).unwrap_err().campo, campo);
        }
        assert_eq!(
            ok("es", "utilidad", None, &"a".repeat(1025)).unwrap_err().campo,
            "cuerpo"
        );
        assert_eq!(
            CambiosPlantilla::nuevo(None, None, None, None, None)
                .unwrap_err()
                .campo,
            "cambios"
        );
        assert!(CambiosPlantilla::nuevo(None, None, None, None, Some("rechazada")).is_ok());
    }

    #[test]
    fn la_respuesta_rapida_valida_titulo_y_texto() {
        assert!(NuevaRespuesta::nuevo("Medios de pago", "Yape o transferencia").is_ok());
        assert_eq!(
            NuevaRespuesta::nuevo(&"a".repeat(81), "x").unwrap_err().campo,
            "titulo"
        );
        assert_eq!(NuevaRespuesta::nuevo("x", "").unwrap_err().campo, "texto");
        assert_eq!(CambiosRespuesta::nuevo(None, None).unwrap_err().campo, "cambios");
    }
}
