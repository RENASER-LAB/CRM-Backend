//! El catálogo de permisos (spec 013, 013-R1): una sola fuente, global y fija. Las reglas de acceso preguntan por un
//! permiso, nunca por el nombre de un rol. La tabla `usuarios.permisos` se llena con estos mismos códigos y una prueba de
//! integración comprueba que no se separen.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

/// Declara el enum y su catálogo desde una sola lista, para que ninguna variante se quede sin código ni fuera de
/// [`Permiso::TODOS`].
macro_rules! catalogo {
    ($($variante:ident => ($codigo:literal, $descripcion:literal)),+ $(,)?) => {
        /// Algo que un rol puede hacer. Cada fase suma los suyos (chats, pagos, IA…); hoy solo los que usa el código.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Permiso {
            $(
                #[doc = $descripcion]
                $variante,
            )+
        }

        impl Permiso {
            /// Todos los permisos del catálogo, en el orden en que se declaran.
            pub const TODOS: &'static [Permiso] = &[$(Self::$variante),+];

            /// El código de texto estable (`personas:manejar`): el que se guarda en la base y viaja por la API.
            pub const fn codigo(self) -> &'static str {
                match self {
                    $(Self::$variante => $codigo,)+
                }
            }

            /// Qué permite, en palabras de negocio, para mostrarlo en la pantalla de permisos.
            pub const fn descripcion(self) -> &'static str {
                match self {
                    $(Self::$variante => $descripcion,)+
                }
            }
        }
    };
}

catalogo! {
    PersonasVer => ("personas:ver", "Ver las personas de la empresa"),
    PersonasManejar => ("personas:manejar", "Agregar personas, cambiarles el rol y suspenderlas"),
    RolesVer => ("roles:ver", "Ver los roles y sus permisos"),
    RolesManejar => ("roles:manejar", "Cambiar los permisos de los roles"),
    MarcasVer => ("marcas:ver", "Ver las marcas de la empresa"),
    MarcasManejar => ("marcas:manejar", "Crear y cambiar las marcas, y asignarlas a las personas"),
    AuditoriaVer => ("auditoria:ver", "Ver la auditoría de la empresa"),
    InvitacionesManejar => ("invitaciones:manejar", "Invitar personas por correo, reenviar y anular invitaciones"),
    PublicacionesPedir => ("publicaciones:pedir", "Pedir publicaciones al agente, por persona o por IA"),
    PublicacionesVer => ("publicaciones:ver", "Ver las publicaciones y su estado"),
    ContactosVer => ("contactos:ver", "Ver los contactos de la empresa, sus datos y su consentimiento"),
    ContactosManejar => ("contactos:manejar", "Crear y cambiar contactos y registrar su consentimiento"),
    ChatsVer => ("chats:ver", "Ver los números y los chats de la empresa"),
    ChatsAtender => ("chats:atender", "Tomar chats, responder, pasarlos y resolverlos"),
    ChatsAdministrar => ("chats:administrar", "Dar de alta y editar los números de WhatsApp, las plantillas y las respuestas rápidas"),
    SeguimientoVer => ("seguimiento:ver", "Ver el seguimiento de las personas interesadas: bandeja, kanban, tareas e indicadores"),
    SeguimientoManejar => ("seguimiento:manejar", "Crear oportunidades, moverlas de etapa, cambiar su asesor, marcar tareas y registrar interacciones"),
    SeguimientoVerTodo => ("seguimiento:ver_todo", "Ver el seguimiento de toda la empresa, no solo lo propio"),
    ProductosManejar => ("productos:manejar", "Crear y cambiar los productos y sus precios"),
    EventosManejar => ("eventos:manejar", "Crear y cambiar los eventos, sus fechas, sus cupos y sus recordatorios"),
    EventosVer => ("eventos:ver", "Ver los eventos, sus inscritos y su lista de espera"),
    InscripcionesManejar => ("inscripciones:manejar", "Inscribir personas a un evento, cambiar o anular su inscripción y manejar la lista de espera"),
    PagosValidar => ("pagos:validar", "Registrar pagos con captura y aprobarlos o rechazarlos"),
    CheckinRegistrar => ("checkin:registrar", "Registrar la asistencia de los inscritos en un evento y deshacerla"),
    ReembolsosRegistrar => ("reembolsos:registrar", "Pedir un reembolso de un pago"),
    ReembolsosAprobar => ("reembolsos:aprobar", "Aprobar o rechazar los reembolsos pedidos"),
    CampanasVer => ("campanas:ver", "Ver las campañas, sus landings, pasos y revisiones"),
    CampanasManejar => ("campanas:manejar", "Crear y editar campañas, landings, cuestionarios y pasos; subir y aprobar páginas"),
    CampanasPublicar => ("campanas:publicar", "Publicar y terminar campañas"),
    LandingsGenerar => ("landings:generar", "Pedir, cambiar y cancelar landings con IA (gasta el cupo del plan)"),
    AnunciosVer => ("anuncios:ver", "Ver las cuentas que anuncian, los Pixeles y su estado"),
    AnunciosManejar => ("anuncios:manejar", "Registrar y cambiar cuentas que anuncian y Pixeles"),
    PublicacionesAprobar => ("publicaciones:aprobar", "Aprobar o devolver las publicaciones que esperan a Coordinación"),
    PublicacionesProgramar => ("publicaciones:programar", "Elegir dónde y cuándo sale una publicación, cancelar y reintentar sus salidas"),
    PublicacionesReglas => ("publicaciones:reglas", "Decidir qué formatos pasan siempre por Coordinación"),
    DocumentosVer => ("documentos:ver", "Ver los documentos que consulta la IA, su estado y a qué roles se entregan"),
    DocumentosManejar => ("documentos:manejar", "Subir documentos para la IA, elegir a qué roles se entregan, retirarlos y reintentarlos"),
    StudiosVer => ("studios:ver", "Ver las producciones de video, sus materiales y el perfil de marca"),
    StudiosPedir => ("studios:pedir", "Pedir producciones de video y registrar material"),
    StudiosAprobar => ("studios:aprobar", "Aprobar o devolver los videos listos para revisión"),
}

impl Permiso {
    /// Busca un permiso por su código; `None` si no está en el catálogo. Es la entrada de los códigos que llegan por
    /// HTTP o desde la base, y la inversa de [`Permiso::codigo`].
    pub fn desde_codigo(codigo: &str) -> Option<Self> {
        Self::TODOS.iter().copied().find(|p| p.codigo() == codigo)
    }
}

impl fmt::Display for Permiso {
    /// Muestra el código, igual que viaja por la API.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.codigo())
    }
}

impl Serialize for Permiso {
    /// Sale como su código de texto, no como el nombre de la variante.
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.codigo())
    }
}

impl<'de> Deserialize<'de> for Permiso {
    /// Entra solo un código del catálogo, con [`Permiso::desde_codigo`]; cualquier otro texto es un error de entrada.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let codigo = String::deserialize(d)?;
        Self::desde_codigo(&codigo).ok_or_else(|| serde::de::Error::custom("permiso desconocido"))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn el_catalogo_trae_los_cuarenta_permisos_de_la_fase() {
        let codigos: Vec<&str> = Permiso::TODOS.iter().map(|p| p.codigo()).collect();
        assert_eq!(
            codigos,
            [
                "personas:ver",
                "personas:manejar",
                "roles:ver",
                "roles:manejar",
                "marcas:ver",
                "marcas:manejar",
                "auditoria:ver",
                "invitaciones:manejar",
                "publicaciones:pedir",
                "publicaciones:ver",
                "contactos:ver",
                "contactos:manejar",
                "chats:ver",
                "chats:atender",
                "chats:administrar",
                "seguimiento:ver",
                "seguimiento:manejar",
                "seguimiento:ver_todo",
                "productos:manejar",
                "eventos:manejar",
                "eventos:ver",
                "inscripciones:manejar",
                "pagos:validar",
                "checkin:registrar",
                "reembolsos:registrar",
                "reembolsos:aprobar",
                "campanas:ver",
                "campanas:manejar",
                "campanas:publicar",
                "landings:generar",
                "anuncios:ver",
                "anuncios:manejar",
                "publicaciones:aprobar",
                "publicaciones:programar",
                "publicaciones:reglas",
                "documentos:ver",
                "documentos:manejar",
                "studios:ver",
                "studios:pedir",
                "studios:aprobar",
            ]
        );
    }

    #[test]
    fn los_codigos_y_las_descripciones_no_se_repiten_ni_quedan_vacios() {
        let codigos: HashSet<_> = Permiso::TODOS.iter().map(|p| p.codigo()).collect();
        let descripciones: HashSet<_> = Permiso::TODOS.iter().map(|p| p.descripcion()).collect();
        assert_eq!(codigos.len(), Permiso::TODOS.len());
        assert_eq!(descripciones.len(), Permiso::TODOS.len());
        assert!(Permiso::TODOS.iter().all(|p| !p.descripcion().is_empty()));
    }

    #[test]
    fn cada_codigo_vuelve_a_su_permiso_y_uno_desconocido_no() {
        for p in Permiso::TODOS {
            assert_eq!(Permiso::desde_codigo(p.codigo()), Some(*p));
        }
        for malo in [
            "",
            "personas",
            "PERSONAS:VER",
            " personas:ver",
            "chats:ver ",
            "personas:ver\n",
        ] {
            assert_eq!(Permiso::desde_codigo(malo), None, "{malo:?}");
        }
    }

    #[test]
    fn por_json_sale_y_entra_como_su_codigo() {
        let json = serde_json::to_string(&Permiso::PersonasManejar).unwrap();
        assert_eq!(json, "\"personas:manejar\"");
        assert_eq!(
            serde_json::from_str::<Permiso>(&json).unwrap(),
            Permiso::PersonasManejar
        );
        assert!(serde_json::from_str::<Permiso>("\"PersonasManejar\"").is_err());
        assert!(serde_json::from_str::<Permiso>("\"chats:desconocido\"").is_err());
        assert!(serde_json::from_str::<Permiso>("7").is_err());
    }
}
