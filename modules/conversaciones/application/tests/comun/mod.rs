//! Dobles en memoria de los puertos de chats, con las mismas reglas que PostgreSQL (LSP): el chat se guarda solo si su versión
//! coincide, el `id_externo` es único por empresa, un chat abierto por contacto y línea, el estado de la entrega solo avanza y
//! la cola arrienda y se agota. La hora es un reloj de mentira que la prueba mueve. Cada cambio anota su fila de auditoría
//! (quién y qué) en la misma lista. Solo para pruebas.
#![allow(clippy::unwrap_used, dead_code)]

use conversaciones_api::{
    ARRIENDOS_MAXIMOS, ConfirmacionDeEntrega, Entrega, ErrorEncolarPlantilla, EstadoCanal, MensajeParaEnviar,
    Plataforma,
};
use conversaciones_application::ports::outbound::{
    CargarChat, CargarMensaje, CargarPlantilla, ChatCargado, ColaDePlantillas, ColaDeSalida,
    ConsultaAsesores, ConsultaEmpresa, ContactoDelChat, ContactosDelChat, CuentasDelBot, DestinoDePlantilla,
    EntranteAGuardar, ErrorContacto, ErrorGuardar, EstadoEmpresa, FiltroCanales, FiltroLectura,
    GuardarCalificacion, GuardarCambio, GuardarCanal, GuardarEntrante, GuardarLectura, GuardarLinea,
    GuardarMensajeDelBot, GuardarNota, GuardarPlantilla, GuardarReenvio, GuardarRespuesta,
    GuardarRespuestaRapida, LeerBandeja, LeerCanales, LeerChat, LeerLineas, LeerMarcasVisibles,
    LeerPlantillas, LeerRespuestasRapidas, LineaDelBot, MensajeCargado, MensajeGuardado, NotaGuardada,
    ReconocerEntrante, Reloj,
};
use conversaciones_application::{
    CanalVista, ChatDetalleVista, ChatResumenVista, EntranteRegistrado, LineaVista, PlantillaVista,
    RespuestaRapidaVista,
};
use conversaciones_domain::{
    AutorMensaje, Cambio, CambiosCanal, CambiosLinea, CambiosPlantilla, CambiosRespuesta, ClaveDeEncolado,
    Conversacion, CursorMensajes, DatosConversacion, EstadoConversacion, EstadoDeCanal, EstadoEntrega,
    IdExterno, MensajeDelEquipo, MensajeNuevo, Nota, NuevaCalificacion, NuevaLinea, NuevaPlantilla,
    NuevaRespuesta, NuevoCanal, Plantilla, PlantillaAEnviar, Tema, TipoMensaje,
};
use kernel::{
    Actor, Autor, CanalId, ContactoId, ConversacionId, EmpresaId, ErrorAlmacen, Limite, MarcaId,
    MarcasVisibles, Membresia, MensajeId, Permiso, PlantillaId, UsuarioId, Version,
};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xE));
pub const OTRA_EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xF));
pub const ANA: UsuarioId = UsuarioId::desde(Uuid::from_u128(1));
pub const LUIS: UsuarioId = UsuarioId::desde(Uuid::from_u128(2));
pub const LINEA: CanalId = CanalId::desde(Uuid::from_u128(0x10));
pub const TELEFONO_LINEA: &str = "+51900000930";
/// Un segundo número de la misma empresa, con su propia cuenta de servicio.
pub const LINEA_B: CanalId = CanalId::desde(Uuid::from_u128(0x11));
pub const TELEFONO_LINEA_B: &str = "+51900000318";
/// Las cuentas de servicio (`client_id` de Keycloak) del número A y del B.
pub const CLIENTE_A: &str = "bot-a";
pub const CLIENTE_B: &str = "bot-b";
/// Dos marcas de la empresa (spec 028): la A es la del número `LINEA` y la B, la del `LINEA_B`, cuando la prueba se las pone.
pub const MARCA_A: MarcaId = MarcaId::desde(Uuid::from_u128(0xA1));
pub const MARCA_B: MarcaId = MarcaId::desde(Uuid::from_u128(0xB1));

/// La cuenta de servicio de un cliente de Keycloak, como la deja el middleware del bot.
pub fn cuenta(cliente: &str) -> kernel::CuentaBot {
    kernel::CuentaBot {
        cliente: cliente.to_owned(),
    }
}

/// Una conversación guardada, con su empresa.
#[derive(Clone)]
pub struct FilaChat {
    pub empresa: EmpresaId,
    pub chat: Conversacion,
}

/// Un mensaje guardado.
#[derive(Clone, Debug)]
pub struct FilaMensaje {
    pub id: MensajeId,
    pub chat: ConversacionId,
    pub autor: AutorMensaje,
    pub contenido: Option<String>,
    pub id_externo: Option<String>,
    pub estado: Option<EstadoEntrega>,
    /// La plantilla con que se mandó, si fue una plantilla.
    pub plantilla: Option<PlantillaId>,
}

/// La salida de un mensaje del equipo: `pendiente`, `arrendada` o `terminada`.
#[derive(Clone, Debug)]
pub struct FilaSalida {
    pub mensaje: MensajeId,
    pub estado: &'static str,
    pub intentos: u32,
}

#[derive(Default)]
pub struct Datos {
    pub chats: Vec<FilaChat>,
    pub responsables: HashMap<CanalId, UsuarioId>,
    pub mensajes: Vec<FilaMensaje>,
    pub salidas: Vec<FilaSalida>,
    pub notas: Vec<(ConversacionId, UsuarioId, String)>,
    pub pases: Vec<(ConversacionId, &'static str)>,
    pub calificaciones: Vec<(ConversacionId, &'static str)>,
    /// Lo que se anotó en la auditoría: (tipo de autor, acción).
    pub auditoria: Vec<(&'static str, &'static str)>,
    pub plantillas: Vec<(EmpresaId, Plantilla)>,
    pub contactos: HashMap<String, ContactoId>,
    pub llamadas_a_contactos: u32,
    pub asesores: HashSet<UsuarioId>,
    pub empresas: HashMap<EmpresaId, EstadoEmpresa>,
    pub ahora: Option<OffsetDateTime>,
    /// La próxima vez que se guarde un cambio, otra persona ya lo cambió (sube la versión por debajo).
    pub otro_cambia_antes: bool,
    /// Los chats que alguien marcó como leídos.
    pub leidos: Vec<ConversacionId>,
    pub cae: bool,
    pub filtro_pedido: Option<FiltroLectura>,
    pub siguiente: u128,
    /// La marca de cada número (sin entrada, el número no tiene marca).
    pub marca_de_linea: HashMap<CanalId, MarcaId>,
    /// Las marcas que ve cada persona; sin entrada, ve todas (como quien no tiene marcas asignadas).
    pub marcas_de_personas: HashMap<UsuarioId, MarcasVisibles>,
    /// Cuántas veces se preguntó qué marcas ve una persona.
    pub preguntas_de_marcas: u32,
    /// Las marcas con que se llamó a cada lectura (`lineas`, `chat`, `plantillas`), en orden.
    pub marcas_pedidas: Vec<(&'static str, MarcasVisibles)>,
    /// Los canales de redes de cada empresa y las marcas que existen (la clave foránea de PostgreSQL).
    pub canales: Vec<(EmpresaId, CanalVista)>,
    pub marcas: Vec<(EmpresaId, MarcaId)>,
    /// Las plantillas por nombre: empresa, número, nombre, si Meta la aprobó e id.
    pub catalogo: Vec<(EmpresaId, CanalId, String, bool, PlantillaId)>,
    /// Lo que se encoló como mensaje del sistema: mensaje, número, contacto, plantilla y variables.
    pub encolados: Vec<(MensajeId, CanalId, ContactoId, PlantillaId, Vec<String>)>,
    /// Las claves de idempotencia de lo encolado: (empresa, clave) -> mensaje.
    pub claves: HashMap<(EmpresaId, String), MensajeId>,
}

/// El mundo en memoria: el almacén, las empresas, los asesores, los contactos y el reloj. Se clona para que la prueba mire lo
/// mismo que usa el servicio.
#[derive(Clone)]
pub struct Mundo(pub Arc<Mutex<Datos>>);

pub fn ahora() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_765_000_000).unwrap()
}

impl Mundo {
    /// Una empresa activa con una línea (`+51900000930`), la plantilla aprobada «seguimiento» y dos asesores (Ana y Luis).
    pub fn nuevo() -> Self {
        let mut d = Datos {
            ahora: Some(ahora()),
            siguiente: 1000,
            ..Datos::default()
        };
        d.empresas.insert(EMPRESA, EstadoEmpresa::Activa);
        d.empresas.insert(OTRA_EMPRESA, EstadoEmpresa::Activa);
        d.asesores.extend([ANA, LUIS]);
        d.plantillas.push((
            EMPRESA,
            Plantilla {
                id: PlantillaId::desde(Uuid::from_u128(0x50)),
                canal: LINEA,
                cuerpo: "Hola, ¿sigues interesada?".into(),
                aprobada: true,
            },
        ));
        Self(Arc::new(Mutex::new(d)))
    }

    pub fn con<T>(&self, f: impl FnOnce(&mut Datos) -> T) -> T {
        f(&mut self.0.lock().unwrap())
    }

    /// Agrega un chat ya armado y devuelve su id.
    pub fn chat(
        &self,
        estado: EstadoConversacion,
        asesor: Option<UsuarioId>,
        ultimo: Option<OffsetDateTime>,
    ) -> ConversacionId {
        self.chat_en(LINEA, estado, asesor, ultimo)
    }

    /// Lo mismo, en el número que se diga.
    pub fn chat_en(
        &self,
        linea: CanalId,
        estado: EstadoConversacion,
        asesor: Option<UsuarioId>,
        ultimo: Option<OffsetDateTime>,
    ) -> ConversacionId {
        self.con(|d| {
            d.siguiente += 1;
            let id = ConversacionId::desde(Uuid::from_u128(d.siguiente));
            let motivo = (estado == EstadoConversacion::Cerrada)
                .then_some(conversaciones_domain::MotivoCierre::Inscrito);
            let chat = Conversacion::reconstruir(DatosConversacion {
                id,
                contacto: ContactoId::desde(Uuid::from_u128(0xC0)),
                canal: linea,
                tema: Tema::Cliente,
                estado,
                asesor,
                motivo_cierre: motivo,
                ultimo_mensaje_contacto_en: ultimo,
                version: Version(1),
            })
            .unwrap();
            d.chats.push(FilaChat {
                empresa: EMPRESA,
                chat,
            });
            id
        })
    }

    /// Le pone marca a un número (sin ella, el número no tiene marca).
    pub fn marca_de(&self, linea: CanalId, marca: MarcaId) {
        self.con(|d| d.marca_de_linea.insert(linea, marca));
    }

    /// Esta persona ve solo estas marcas (las que le asignó el Administrador).
    pub fn ve_solo(&self, persona: UsuarioId, marcas: &[MarcaId]) {
        self.con(|d| {
            d.marcas_de_personas
                .insert(persona, MarcasVisibles::Solo(marcas.to_vec()))
        });
    }

    /// El chat guardado.
    pub fn leer(&self, id: ConversacionId) -> Conversacion {
        self.con(|d| d.chats.iter().find(|f| f.chat.id() == id).unwrap().chat.clone())
    }

    pub fn mover_reloj(&self, d: Duration) {
        self.con(|x| x.ahora = Some(x.ahora.unwrap() + d));
    }

    pub fn auditoria(&self) -> Vec<(&'static str, &'static str)> {
        self.con(|d| d.auditoria.clone())
    }

    /// Vence el arriendo de todo lo arrendado: vuelve a estar disponible.
    pub fn vencer_arriendos(&self) {
        self.con(|d| {
            for s in d.salidas.iter_mut().filter(|s| s.estado == "arrendada") {
                s.estado = "vencida";
            }
        });
    }

    fn falla(&self) -> Result<(), ErrorAlmacen> {
        if self.con(|d| d.cae) {
            Err(ErrorAlmacen::NoDisponible)
        } else {
            Ok(())
        }
    }
}

/// Un actor de la empresa con esos permisos y membresía activa.
pub fn actor(persona: UsuarioId, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(persona),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: EMPRESA,
            rol: "Rol".into(),
            permisos: permisos.to_vec(),
            activa: true,
        }],
    }
}

pub fn atiende(persona: UsuarioId) -> Actor {
    actor(persona, &[Permiso::ChatsVer, Permiso::ChatsAtender])
}

pub fn solo_ve(persona: UsuarioId) -> Actor {
    actor(persona, &[Permiso::ChatsVer])
}

fn fila(d: &mut Datos, empresa: EmpresaId, id: ConversacionId) -> Option<&mut FilaChat> {
    d.chats
        .iter_mut()
        .find(|f| f.empresa == empresa && f.chat.id() == id)
}

/// El número de un chat guardado.
fn canal_de_chat(d: &Datos, chat: ConversacionId) -> Option<CanalId> {
    d.chats
        .iter()
        .find(|f| f.chat.id() == chat)
        .map(|f| f.chat.canal())
}

fn tipo_de(autor: &Autor) -> &'static str {
    autor.tipo().codigo()
}

impl Reloj for Mundo {
    fn ahora(&self) -> OffsetDateTime {
        self.con(|d| d.ahora.unwrap())
    }
}

impl ConsultaEmpresa for Mundo {
    async fn estado(&self, empresa: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        self.falla()?;
        Ok(self.con(|d| d.empresas.get(&empresa).copied()))
    }
}

impl ConsultaAsesores for Mundo {
    async fn asesores(&self, _: EmpresaId) -> Result<Vec<(UsuarioId, String)>, ErrorAlmacen> {
        let mut v: Vec<UsuarioId> = self.con(|d| d.asesores.iter().copied().collect());
        v.sort();
        Ok(v.into_iter()
            .map(|id| (id, format!("Asesor {}", id.valor().as_u128())))
            .collect())
    }

    async fn es_asesor(&self, _: EmpresaId, persona: UsuarioId) -> Result<bool, ErrorAlmacen> {
        Ok(self.con(|d| d.asesores.contains(&persona)))
    }
}

impl ContactosDelChat for Mundo {
    /// Como `contactos-api`: idempotente por teléfono, y un teléfono sin `+` no es válido.
    async fn buscar_o_crear(&self, _: EmpresaId, telefono: &str) -> Result<ContactoDelChat, ErrorContacto> {
        if !telefono.starts_with('+') {
            return Err(ErrorContacto::TelefonoInvalido);
        }
        Ok(self.con(|d| {
            d.llamadas_a_contactos += 1;
            let n = d.contactos.len() as u128 + 0x100;
            let id = *d
                .contactos
                .entry(telefono.to_owned())
                .or_insert(ContactoId::desde(Uuid::from_u128(n)));
            ContactoDelChat {
                id,
                nombre: None,
                telefono: Some(telefono.to_owned()),
            }
        }))
    }
}

impl CargarChat for Mundo {
    async fn cargar(
        &self,
        empresa: EmpresaId,
        chat: ConversacionId,
    ) -> Result<Option<ChatCargado>, ErrorAlmacen> {
        self.falla()?;
        Ok(self.con(|d| {
            let c = fila(d, empresa, chat)?.chat.clone();
            let responsable = d.responsables.get(&c.canal()).copied();
            let marca = d.marca_de_linea.get(&c.canal()).copied();
            Some(ChatCargado {
                conversacion: c,
                responsable,
                marca,
            })
        }))
    }
}

impl CargarPlantilla for Mundo {
    async fn plantilla(
        &self,
        empresa: EmpresaId,
        id: PlantillaId,
    ) -> Result<Option<Plantilla>, ErrorAlmacen> {
        Ok(self.con(|d| {
            d.plantillas
                .iter()
                .find(|(e, p)| *e == empresa && p.id == id)
                .map(|(_, p)| p.clone())
        }))
    }
}

impl GuardarCambio for Mundo {
    /// Como el `UPDATE … WHERE version = …`: si la versión ya no coincide, es un conflicto.
    async fn guardar_cambio(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: &Conversacion,
        cambio: &Cambio,
    ) -> Result<Version, ErrorGuardar> {
        self.falla()?;
        self.con(|d| {
            let interfiere = std::mem::take(&mut d.otro_cambia_antes);
            let f = fila(d, empresa, conversacion.id()).ok_or(ErrorGuardar::NoExiste)?;
            if interfiere || f.chat.version() != conversacion.version() {
                return Err(ErrorGuardar::ConflictoVersion);
            }
            let nueva = Version(conversacion.version().0 + 1);
            f.chat = Conversacion::reconstruir(DatosConversacion {
                id: conversacion.id(),
                contacto: conversacion.contacto(),
                canal: conversacion.canal(),
                tema: conversacion.tema(),
                estado: conversacion.estado(),
                asesor: conversacion.asesor(),
                motivo_cierre: conversacion.motivo_cierre(),
                ultimo_mensaje_contacto_en: conversacion.ultimo_mensaje_contacto_en(),
                version: nueva,
            })
            .unwrap();
            if let Some(p) = &cambio.pase {
                d.pases.push((conversacion.id(), p.destino.codigo()));
            }
            d.auditoria.push((tipo_de(autor), cambio.accion.codigo()));
            Ok(nueva)
        })
    }
}

impl GuardarRespuesta for Mundo {
    /// Mensaje y salida juntos; exige que el chat siga con quien responde.
    async fn guardar_respuesta(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        conversacion: &Conversacion,
        mensaje: &MensajeDelEquipo,
    ) -> Result<MensajeGuardado, ErrorGuardar> {
        self.falla()?;
        self.con(|d| {
            let f = fila(d, empresa, conversacion.id()).ok_or(ErrorGuardar::NoExiste)?;
            if !f.chat.es_de(mensaje.autor) {
                return Err(ErrorGuardar::ConflictoVersion);
            }
            d.siguiente += 1;
            let id = MensajeId::desde(Uuid::from_u128(d.siguiente));
            d.mensajes.push(FilaMensaje {
                id,
                chat: conversacion.id(),
                autor: AutorMensaje::Equipo,
                contenido: Some(mensaje.contenido.clone()),
                id_externo: None,
                estado: None,
                plantilla: mensaje.plantilla,
            });
            d.salidas.push(FilaSalida {
                mensaje: id,
                estado: "pendiente",
                intentos: 0,
            });
            d.auditoria.push((tipo_de(autor), "responder"));
            Ok(MensajeGuardado {
                id,
                enviado_en: d.ahora.unwrap(),
            })
        })
    }
}

impl GuardarNota for Mundo {
    async fn guardar_nota(
        &self,
        autor: &Autor,
        _: EmpresaId,
        conversacion: ConversacionId,
        _: ContactoId,
        por: UsuarioId,
        nota: &Nota,
    ) -> Result<NotaGuardada, ErrorGuardar> {
        self.con(|d| {
            d.notas.push((conversacion, por, nota.como_texto().to_owned()));
            d.auditoria.push((tipo_de(autor), "anotar"));
            Ok(NotaGuardada {
                id: Uuid::from_u128(d.notas.len() as u128),
                creado_en: d.ahora.unwrap(),
            })
        })
    }
}

impl ReconocerEntrante for Mundo {
    /// El mensaje de esa línea con ese `id_externo`; uno de otra línea no cuenta.
    async fn reconocer(
        &self,
        _: EmpresaId,
        linea: CanalId,
        id_externo: &IdExterno,
    ) -> Result<Option<(ConversacionId, MensajeId)>, ErrorAlmacen> {
        Ok(self.con(|d| {
            d.mensajes
                .iter()
                .find(|m| {
                    m.id_externo.as_deref() == Some(id_externo.como_texto())
                        && canal_de_chat(d, m.chat) == Some(linea)
                })
                .map(|m| (m.chat, m.id))
        }))
    }
}

impl CuentasDelBot for Mundo {
    /// Cada cuenta es de un número: `bot-a` del A y `bot-b` del B; otra no es de ninguno.
    async fn de_cliente(&self, cliente: &str) -> Result<Option<LineaDelBot>, ErrorAlmacen> {
        Ok(match cliente {
            CLIENTE_A => Some(LineaDelBot {
                empresa: EMPRESA,
                linea: LINEA,
                telefono: TELEFONO_LINEA.into(),
            }),
            CLIENTE_B => Some(LineaDelBot {
                empresa: EMPRESA,
                linea: LINEA_B,
                telefono: TELEFONO_LINEA_B.into(),
            }),
            _ => None,
        })
    }
}

impl GuardarEntrante for Mundo {
    /// Un chat abierto por contacto y línea: usa el abierto o crea uno nuevo (en `bot`, o `esperando` si es de contratación).
    async fn guardar_entrante(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        e: &EntranteAGuardar,
    ) -> Result<EntranteRegistrado, ErrorGuardar> {
        self.con(|d| {
            if let Some(m) = d
                .mensajes
                .iter()
                .find(|m| m.id_externo.as_deref() == Some(e.mensaje.id_externo.como_texto()))
            {
                // Como en la base: un id ya usado en OTRO número no es un duplicado de este; choca sin decir de quién es.
                if canal_de_chat(d, m.chat) != Some(e.linea) {
                    return Err(ErrorGuardar::IdExternoRepetido);
                }
                return Ok(EntranteRegistrado {
                    conversacion: m.chat,
                    mensaje: m.id,
                    duplicado: true,
                    chat_nuevo: false,
                });
            }
            let hora = e.mensaje.enviado_en.unwrap_or(d.ahora.unwrap());
            let abierto = d.chats.iter().position(|f| {
                f.empresa == empresa
                    && f.chat.contacto() == e.contacto
                    && f.chat.canal() == e.linea
                    && f.chat.estado() != EstadoConversacion::Cerrada
            });
            d.siguiente += 1;
            let (indice, chat_nuevo) = match abierto {
                Some(i) => (i, false),
                None => {
                    let id = ConversacionId::desde(Uuid::from_u128(d.siguiente));
                    d.siguiente += 1;
                    let chat = Conversacion::reconstruir(DatosConversacion {
                        id,
                        contacto: e.contacto,
                        canal: e.linea,
                        tema: e.tema,
                        estado: e.tema.estado_inicial(),
                        asesor: None,
                        motivo_cierre: None,
                        ultimo_mensaje_contacto_en: None,
                        version: Version(1),
                    })
                    .unwrap();
                    d.chats.push(FilaChat { empresa, chat });
                    (d.chats.len() - 1, true)
                }
            };
            let anterior = d.chats[indice].chat.clone();
            let ultimo = anterior
                .ultimo_mensaje_contacto_en()
                .map_or(hora, |u| u.max(hora));
            d.chats[indice].chat = Conversacion::reconstruir(DatosConversacion {
                id: anterior.id(),
                contacto: anterior.contacto(),
                canal: anterior.canal(),
                tema: anterior.tema(),
                estado: anterior.estado(),
                asesor: anterior.asesor(),
                motivo_cierre: anterior.motivo_cierre(),
                ultimo_mensaje_contacto_en: Some(ultimo),
                version: anterior.version(),
            })
            .unwrap();
            let id = MensajeId::desde(Uuid::from_u128(d.siguiente));
            d.mensajes.push(FilaMensaje {
                id,
                chat: anterior.id(),
                autor: AutorMensaje::Contacto,
                contenido: e.mensaje.contenido.as_ref().map(|c| c.como_texto().to_owned()),
                id_externo: Some(e.mensaje.id_externo.como_texto().to_owned()),
                estado: None,
                plantilla: None,
            });
            d.auditoria.push((tipo_de(autor), "recibir_mensaje"));
            Ok(EntranteRegistrado {
                conversacion: anterior.id(),
                mensaje: id,
                duplicado: false,
                chat_nuevo,
            })
        })
    }
}

impl GuardarMensajeDelBot for Mundo {
    async fn guardar_mensaje_del_bot(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        conversacion: ConversacionId,
        m: &MensajeNuevo,
    ) -> Result<(MensajeId, bool), ErrorGuardar> {
        self.con(|d| {
            if canal_de_chat(d, conversacion) != Some(linea) {
                return Err(ErrorGuardar::NoExiste);
            }
            if let Some(x) = d
                .mensajes
                .iter()
                .find(|x| x.id_externo.as_deref() == Some(m.id_externo.como_texto()))
            {
                return if canal_de_chat(d, x.chat) == Some(linea) {
                    Ok((x.id, true))
                } else {
                    Err(ErrorGuardar::IdExternoRepetido)
                };
            }
            fila(d, empresa, conversacion).ok_or(ErrorGuardar::NoExiste)?;
            d.siguiente += 1;
            let id = MensajeId::desde(Uuid::from_u128(d.siguiente));
            d.mensajes.push(FilaMensaje {
                id,
                chat: conversacion,
                autor: AutorMensaje::Ia,
                contenido: m.contenido.as_ref().map(|c| c.como_texto().to_owned()),
                id_externo: Some(m.id_externo.como_texto().to_owned()),
                estado: None,
                plantilla: None,
            });
            d.auditoria.push((tipo_de(autor), "registrar_mensaje_del_bot"));
            Ok((id, false))
        })
    }
}

impl GuardarCalificacion for Mundo {
    async fn guardar_calificacion(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        conversacion: ConversacionId,
        c: &NuevaCalificacion,
    ) -> Result<(), ErrorGuardar> {
        self.con(|d| {
            fila(d, empresa, conversacion).ok_or(ErrorGuardar::NoExiste)?;
            if canal_de_chat(d, conversacion) != Some(linea) {
                return Err(ErrorGuardar::NoExiste);
            }
            d.calificaciones.push((conversacion, c.temperatura.codigo()));
            d.auditoria.push((tipo_de(autor), "calificar"));
            Ok(())
        })
    }
}

impl ColaDeSalida for Mundo {
    /// Arrienda las pendientes y las de arriendo vencido, las más antiguas primero; al llegar a los arriendos máximos pasa a
    /// fallido en vez de arrendar.
    async fn arrendar(
        &self,
        autor: &Autor,
        _: EmpresaId,
        linea: CanalId,
        limite: u16,
    ) -> Result<Vec<MensajeParaEnviar>, ErrorAlmacen> {
        self.con(|d| {
            let mut dados = Vec::new();
            let ids: Vec<usize> = (0..d.salidas.len())
                .filter(|i| matches!(d.salidas[*i].estado, "pendiente" | "vencida"))
                .filter(|i| {
                    let mensaje = d.salidas[*i].mensaje;
                    d.mensajes
                        .iter()
                        .find(|m| m.id == mensaje)
                        .and_then(|m| canal_de_chat(d, m.chat))
                        == Some(linea)
                })
                .collect();
            for i in ids {
                if dados.len() >= usize::from(limite) {
                    break;
                }
                if d.salidas[i].intentos >= ARRIENDOS_MAXIMOS {
                    d.salidas[i].estado = "terminada";
                    let m = d.salidas[i].mensaje;
                    d.mensajes.iter_mut().find(|x| x.id == m).unwrap().estado = Some(EstadoEntrega::Fallido);
                    continue;
                }
                d.salidas[i].estado = "arrendada";
                d.salidas[i].intentos += 1;
                let m = d
                    .mensajes
                    .iter()
                    .find(|x| x.id == d.salidas[i].mensaje)
                    .unwrap()
                    .clone();
                dados.push(MensajeParaEnviar {
                    id: m.id,
                    conversacion: m.chat,
                    desde_linea: if linea == LINEA_B {
                        TELEFONO_LINEA_B
                    } else {
                        TELEFONO_LINEA
                    }
                    .into(),
                    para_telefono: Some("+51987654321".into()),
                    tipo: "texto",
                    contenido: m.contenido.unwrap_or_default(),
                    plantilla: None,
                    variables: vec![],
                });
            }
            if !dados.is_empty() {
                d.auditoria.push((tipo_de(autor), "arrendar"));
            }
            Ok(dados)
        })
    }

    /// Solo hacia adelante; una confirmación atrasada devuelve el estado en que ya estaba.
    async fn confirmar(
        &self,
        autor: &Autor,
        _: EmpresaId,
        linea: CanalId,
        mensaje: MensajeId,
        c: &ConfirmacionDeEntrega,
    ) -> Result<Entrega, ErrorGuardar> {
        self.con(|d| {
            let pos = d.mensajes.iter().position(|m| {
                m.id == mensaje && m.autor == AutorMensaje::Equipo && canal_de_chat(d, m.chat) == Some(linea)
            });
            let m = &mut d.mensajes[pos.ok_or(ErrorGuardar::NoExiste)?];
            let nuevo = match c.estado {
                Entrega::Enviado => EstadoEntrega::Enviado,
                Entrega::Entregado => EstadoEntrega::Entregado,
                Entrega::Leido => EstadoEntrega::Leido,
                Entrega::Fallido => EstadoEntrega::Fallido,
            };
            if nuevo.puede_venir_de(m.estado) {
                m.estado = Some(nuevo);
                if let Some(x) = &c.id_externo {
                    m.id_externo = Some(x.clone());
                }
                d.auditoria.push((tipo_de(autor), "confirmar_entrega"));
            }
            for s in d.salidas.iter_mut().filter(|s| s.mensaje == mensaje) {
                s.estado = "terminada";
            }
            Ok(
                match d
                    .mensajes
                    .iter()
                    .find(|m| m.id == mensaje)
                    .unwrap()
                    .estado
                    .unwrap()
                {
                    EstadoEntrega::Enviado => Entrega::Enviado,
                    EstadoEntrega::Entregado => Entrega::Entregado,
                    EstadoEntrega::Leido => Entrega::Leido,
                    EstadoEntrega::Fallido => Entrega::Fallido,
                },
            )
        })
    }
}

// Lectura: lo justo para probar cómo el servicio interpreta el filtro y decide el acceso.
impl LeerMarcasVisibles for Mundo {
    /// Lo que se le asignó a la persona; sin asignación, todas. Cuenta las preguntas para probar que no se hacen de más.
    async fn marcas_visibles(
        &self,
        _: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<MarcasVisibles, ErrorAlmacen> {
        self.falla()?;
        Ok(self.con(|d| {
            d.preguntas_de_marcas += 1;
            d.marcas_de_personas
                .get(&usuario)
                .cloned()
                .unwrap_or(MarcasVisibles::Todas)
        }))
    }
}

impl LeerLineas for Mundo {
    /// Guarda las marcas que llegaron y devuelve la línea de siempre.
    async fn lineas(&self, _: EmpresaId, marcas: &MarcasVisibles) -> Result<Vec<LineaVista>, ErrorAlmacen> {
        self.con(|d| d.marcas_pedidas.push(("lineas", marcas.clone())));
        Ok(vec![LineaVista {
            id: LINEA,
            nombre: "Eventos".into(),
            telefono: TELEFONO_LINEA.into(),
            responsable: None,
            marca_id: None,
            client_id: None,
            version: kernel::Version(1),
            usos: vec![],
            esperando: 0,
        }])
    }
}

impl LeerBandeja for Mundo {
    /// Guarda el filtro que llegó y devuelve una fila de más si la prueba pide una página llena.
    async fn bandeja(
        &self,
        _: EmpresaId,
        filtro: &FiltroLectura,
    ) -> Result<Vec<ChatResumenVista>, ErrorAlmacen> {
        self.con(|d| d.filtro_pedido = Some(filtro.clone()));
        Ok(Vec::new())
    }
}

impl LeerChat for Mundo {
    async fn chat(
        &self,
        _: EmpresaId,
        marcas: &MarcasVisibles,
        _: ConversacionId,
        _: Limite,
        _: Option<CursorMensajes>,
    ) -> Result<Option<ChatDetalleVista>, ErrorAlmacen> {
        self.con(|d| d.marcas_pedidas.push(("chat", marcas.clone())));
        Ok(None)
    }
}

impl LeerRespuestasRapidas for Mundo {
    async fn respuestas_rapidas(&self, _: EmpresaId) -> Result<Vec<RespuestaRapidaVista>, ErrorAlmacen> {
        Ok(Vec::new())
    }
}

impl LeerPlantillas for Mundo {
    async fn plantillas(
        &self,
        _: EmpresaId,
        marcas: &MarcasVisibles,
        _: Option<CanalId>,
    ) -> Result<Vec<PlantillaVista>, ErrorAlmacen> {
        self.con(|d| d.marcas_pedidas.push(("plantillas", marcas.clone())));
        Ok(Vec::new())
    }
}

impl CargarMensaje for Mundo {
    async fn mensaje(
        &self,
        _: EmpresaId,
        mensaje: MensajeId,
    ) -> Result<Option<MensajeCargado>, ErrorAlmacen> {
        Ok(self.con(|d| {
            let m = d
                .mensajes
                .iter()
                .find(|m| m.id == mensaje && m.autor == AutorMensaje::Equipo)?;
            Some(MensajeCargado {
                id: m.id,
                conversacion: m.chat,
                autor: Some(ANA),
                tipo: if m.plantilla.is_some() {
                    TipoMensaje::Plantilla
                } else {
                    TipoMensaje::Texto
                },
                contenido: m.contenido.clone(),
                plantilla: m.plantilla,
                entrega: m.estado,
                enviado_en: d.ahora.unwrap(),
            })
        }))
    }
}

impl GuardarReenvio for Mundo {
    /// Solo si sigue fallido; deja la salida pendiente de nuevo y sin intentos.
    async fn guardar_reenvio(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        persona: UsuarioId,
        mensaje: MensajeId,
    ) -> Result<(), ErrorGuardar> {
        self.con(|d| {
            let (chat, plantilla, estado) = d
                .mensajes
                .iter()
                .find(|m| m.id == mensaje)
                .map(|m| (m.chat, m.plantilla, m.estado))
                .ok_or(ErrorGuardar::NoExiste)?;
            // Como el adaptador: solo si sigue fallido, el chat sigue siendo de quien reenvía y la plantilla sigue aprobada.
            let chat_es_suyo = fila(d, empresa, chat).is_some_and(|f| f.chat.es_de(persona));
            let plantilla_vigente = plantilla.is_none_or(|p| {
                d.plantillas
                    .iter()
                    .any(|(e, x)| *e == empresa && x.id == p && x.aprobada)
            });
            if estado != Some(EstadoEntrega::Fallido) || !chat_es_suyo || !plantilla_vigente {
                return Err(ErrorGuardar::ConflictoVersion);
            }
            let m = d
                .mensajes
                .iter_mut()
                .find(|m| m.id == mensaje)
                .ok_or(ErrorGuardar::NoExiste)?;
            m.estado = None;
            for s in d.salidas.iter_mut().filter(|s| s.mensaje == mensaje) {
                s.estado = "pendiente";
                s.intentos = 0;
            }
            d.auditoria.push((tipo_de(autor), "reenviar"));
            Ok(())
        })
    }
}

impl GuardarLectura for Mundo {
    async fn marcar_leido(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        conversacion: ConversacionId,
    ) -> Result<(), ErrorGuardar> {
        self.con(|d| {
            let canal = fila(d, empresa, conversacion)
                .ok_or(ErrorGuardar::NoExiste)?
                .chat
                .canal();
            // Como el `UPDATE`: un chat de una marca que no se ve no existe.
            if let Some(marca) = d.marca_de_linea.get(&canal)
                && !marcas.permite(*marca)
            {
                return Err(ErrorGuardar::NoExiste);
            }
            d.leidos.push(conversacion);
            d.auditoria.push((tipo_de(autor), "marcar_leido"));
            Ok(())
        })
    }
}

// Canales (spec 026): las mismas reglas que PostgreSQL: la cuenta (plataforma e `id_externo`) es única, la marca es de la empresa, la
// versión manda y uno de WhatsApp no se edita aquí. Cada cambio anota su fila de auditoría.
impl GuardarCanal for Mundo {
    async fn crear_canal(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevoCanal,
    ) -> Result<CanalVista, ErrorGuardar> {
        self.con(|d| {
            if n.marca.is_some_and(|m| !d.marcas.contains(&(empresa, m))) {
                return Err(ErrorGuardar::MarcaNoExiste);
            }
            let plataforma = Plataforma::desde_codigo(n.red.codigo()).unwrap();
            // La cuenta es única en todo el sistema (plataforma e `id_externo`); el doble distingue, como PostgreSQL con la seguridad
            // por fila, la de MI empresa de la de otra (issue #28).
            if let Some((dueña, _)) = d
                .canales
                .iter()
                .find(|(_, c)| c.plataforma == plataforma && c.id_externo == n.id_externo.como_texto())
            {
                return Err(if *dueña == empresa {
                    ErrorGuardar::YaExiste("id_externo")
                } else {
                    ErrorGuardar::EnOtraEmpresa("id_externo")
                });
            }
            d.siguiente += 1;
            let vista = CanalVista {
                id: CanalId::desde(Uuid::from_u128(d.siguiente)),
                marca_id: n.marca,
                plataforma,
                nombre: n.nombre.como_texto().to_owned(),
                id_externo: n.id_externo.como_texto().to_owned(),
                estado: EstadoCanal::Conectado,
                requiere_autorizacion: n.requiere_autorizacion,
                integracion_id: None,
                cuenta_anuncios_id: None,
                version: Version(1),
            };
            d.canales.push((empresa, vista.clone()));
            d.auditoria.push((tipo_de(autor), "crear"));
            Ok(vista)
        })
    }

    async fn editar_canal(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        canal: CanalId,
        version: Version,
        c: &CambiosCanal,
    ) -> Result<CanalVista, ErrorGuardar> {
        self.con(|d| {
            if c.marca
                .flatten()
                .is_some_and(|m| !d.marcas.contains(&(empresa, m)))
            {
                return Err(ErrorGuardar::MarcaNoExiste);
            }
            let (_, v) = d
                .canales
                .iter_mut()
                .find(|(e, v)| *e == empresa && v.id == canal)
                .ok_or(ErrorGuardar::NoExiste)?;
            if v.plataforma == Plataforma::Whatsapp {
                return Err(ErrorGuardar::CanalDeWhatsapp);
            }
            if v.version != version {
                return Err(ErrorGuardar::ConflictoVersion);
            }
            if let Some(n) = &c.nombre {
                v.nombre = n.como_texto().to_owned();
            }
            if let Some(m) = c.marca {
                v.marca_id = m;
            }
            if let Some(e) = c.estado {
                v.estado = match e {
                    EstadoDeCanal::Conectado => EstadoCanal::Conectado,
                    EstadoDeCanal::Desconectado => EstadoCanal::Desconectado,
                };
            }
            if let Some(r) = c.requiere_autorizacion {
                v.requiere_autorizacion = r;
            }
            v.version = Version(v.version.0 + 1);
            let vista = v.clone();
            d.auditoria.push((tipo_de(autor), "editar"));
            Ok(vista)
        })
    }
}

impl LeerCanales for Mundo {
    async fn canales(&self, empresa: EmpresaId, f: FiltroCanales) -> Result<Vec<CanalVista>, ErrorAlmacen> {
        Ok(self.con(|d| {
            d.canales
                .iter()
                .filter(|(e, c)| {
                    *e == empresa
                        && f.plataforma.is_none_or(|p| p == c.plataforma)
                        && f.marca.is_none_or(|m| c.marca_id == Some(m))
                })
                .map(|(_, c)| c.clone())
                .collect()
        }))
    }
}

// Lo demás de la administración no se prueba con estos dobles (lo cubren las pruebas de PostgreSQL): solo existe para armar el servicio.
impl GuardarLinea for Mundo {
    async fn crear_linea(&self, _: &Autor, _: EmpresaId, _: &NuevaLinea) -> Result<LineaVista, ErrorGuardar> {
        Err(ErrorGuardar::NoExiste)
    }
    async fn editar_linea(
        &self,
        _: &Autor,
        _: EmpresaId,
        _: CanalId,
        _: Version,
        _: &CambiosLinea,
    ) -> Result<LineaVista, ErrorGuardar> {
        Err(ErrorGuardar::NoExiste)
    }
}

impl GuardarPlantilla for Mundo {
    async fn crear_plantilla(
        &self,
        _: &Autor,
        _: EmpresaId,
        _: &NuevaPlantilla,
    ) -> Result<PlantillaVista, ErrorGuardar> {
        Err(ErrorGuardar::NoExiste)
    }
    async fn editar_plantilla(
        &self,
        _: &Autor,
        _: EmpresaId,
        _: PlantillaId,
        _: Version,
        _: &CambiosPlantilla,
    ) -> Result<PlantillaVista, ErrorGuardar> {
        Err(ErrorGuardar::NoExiste)
    }
}

impl GuardarRespuestaRapida for Mundo {
    async fn crear_respuesta_rapida(
        &self,
        _: &Autor,
        _: EmpresaId,
        _: &NuevaRespuesta,
    ) -> Result<RespuestaRapidaVista, ErrorGuardar> {
        Err(ErrorGuardar::NoExiste)
    }
    async fn editar_respuesta_rapida(
        &self,
        _: &Autor,
        _: EmpresaId,
        _: Uuid,
        _: Version,
        _: &CambiosRespuesta,
    ) -> Result<RespuestaRapidaVista, ErrorGuardar> {
        Err(ErrorGuardar::NoExiste)
    }
}

// Cola de plantillas (spec 026): el primer canal de WhatsApp conectado de la marca (el más antiguo es el primero que se cargó) y, en él,
// la plantilla aprobada con ese nombre.
impl ColaDePlantillas for Mundo {
    async fn destino(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        p: &PlantillaAEnviar,
    ) -> Result<DestinoDePlantilla, ErrorEncolarPlantilla> {
        self.falla()?;
        self.con(|d| {
            let canal = d
                .canales
                .iter()
                .find(|(e, c)| {
                    *e == empresa
                        && c.marca_id == Some(marca)
                        && c.plataforma == Plataforma::Whatsapp
                        && c.estado == EstadoCanal::Conectado
                })
                .map(|(_, c)| c.id)
                .ok_or(ErrorEncolarPlantilla::SinNumero)?;
            d.catalogo
                .iter()
                .find(|(e, c, n, aprobada, _)| {
                    *e == empresa && *c == canal && n == p.nombre.como_texto() && *aprobada
                })
                .map(|(_, _, _, _, id)| DestinoDePlantilla {
                    canal,
                    plantilla: *id,
                })
                .ok_or(ErrorEncolarPlantilla::PlantillaNoDisponible)
        })
    }

    async fn ya_encolado(
        &self,
        empresa: EmpresaId,
        clave: &ClaveDeEncolado,
    ) -> Result<Option<MensajeId>, ErrorEncolarPlantilla> {
        self.falla()?;
        Ok(self.con(|d| d.claves.get(&(empresa, clave.como_texto().to_owned())).copied()))
    }

    async fn encolar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        destino: &DestinoDePlantilla,
        contacto: &ContactoDelChat,
        p: &PlantillaAEnviar,
    ) -> Result<MensajeId, ErrorEncolarPlantilla> {
        self.falla()?;
        Ok(self.con(|d| {
            d.siguiente += 1;
            let id = MensajeId::desde(Uuid::from_u128(d.siguiente));
            let variables = p.variables_como_texto().into_iter().map(str::to_owned).collect();
            d.encolados
                .push((id, destino.canal, contacto.id, destino.plantilla, variables));
            d.auditoria.push((tipo_de(autor), "encolar_plantilla"));
            if let Some(c) = &p.clave {
                d.claves.insert((empresa, c.como_texto().to_owned()), id);
            }
            id
        }))
    }
}
