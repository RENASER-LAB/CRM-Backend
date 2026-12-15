//! Dobles en memoria de los puertos de chats, con las mismas reglas que PostgreSQL (LSP): el chat se guarda solo si su versión
//! coincide, el `id_externo` es único por empresa, un chat abierto por contacto y línea, el estado de la entrega solo avanza y
//! la cola arrienda y se agota. La hora es un reloj de mentira que la prueba mueve. Cada cambio anota su fila de auditoría
//! (quién y qué) en la misma lista. Solo para pruebas.
#![allow(clippy::unwrap_used, dead_code)]

use conversaciones_api::{ARRIENDOS_MAXIMOS, ConfirmacionDeEntrega, Entrega, MensajeParaEnviar};
use conversaciones_application::ports::outbound::{
    CargarChat, CargarPlantilla, ChatCargado, ColaDeSalida, ConsultaAsesores, ConsultaEmpresa,
    ContactoDelChat, ContactosDelChat, EntranteAGuardar, ErrorContacto, ErrorGuardar, EstadoEmpresa,
    FiltroLectura, GuardarCalificacion, GuardarCambio, GuardarEntrante, GuardarMensajeDelBot, GuardarNota,
    GuardarRespuesta, LeerBandeja, LeerChat, LeerLineas, LeerPlantillas, LeerRespuestasRapidas,
    MensajeGuardado, NotaGuardada, ReconocerEntrante, Reconocido, Reloj,
};
use conversaciones_application::{
    ChatDetalleVista, ChatResumenVista, EntranteRegistrado, LineaVista, PlantillaVista, RespuestaRapidaVista,
};
use conversaciones_domain::{
    AutorMensaje, Cambio, Conversacion, CursorMensajes, DatosConversacion, EstadoConversacion, EstadoEntrega,
    IdExterno, MensajeDelEquipo, MensajeNuevo, Nota, NuevaCalificacion, Plantilla, TelefonoDeLinea, Tema,
};
use kernel::{
    Actor, Autor, CanalId, ContactoId, ConversacionId, EmpresaId, ErrorAlmacen, Limite, Membresia, MensajeId,
    Permiso, PlantillaId, UsuarioId, Version,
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
    pub cae: bool,
    pub filtro_pedido: Option<FiltroLectura>,
    pub siguiente: u128,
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
        self.con(|d| {
            d.siguiente += 1;
            let id = ConversacionId::desde(Uuid::from_u128(d.siguiente));
            let motivo = (estado == EstadoConversacion::Cerrada)
                .then_some(conversaciones_domain::MotivoCierre::Inscrito);
            let chat = Conversacion::reconstruir(DatosConversacion {
                id,
                contacto: ContactoId::desde(Uuid::from_u128(0xC0)),
                canal: LINEA,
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

fn fila<'a>(d: &'a mut Datos, empresa: EmpresaId, id: ConversacionId) -> Option<&'a mut FilaChat> {
    d.chats
        .iter_mut()
        .find(|f| f.empresa == empresa && f.chat.id() == id)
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
            Some(ChatCargado {
                conversacion: c,
                responsable,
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
    async fn reconocer(
        &self,
        _: EmpresaId,
        linea: &TelefonoDeLinea,
        id_externo: &IdExterno,
    ) -> Result<Reconocido, ErrorAlmacen> {
        Ok(self.con(|d| Reconocido {
            linea: (linea.como_texto() == TELEFONO_LINEA).then_some(LINEA),
            existente: d
                .mensajes
                .iter()
                .find(|m| m.id_externo.as_deref() == Some(id_externo.como_texto()))
                .map(|m| (m.chat, m.id)),
        }))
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
        conversacion: ConversacionId,
        m: &MensajeNuevo,
    ) -> Result<(MensajeId, bool), ErrorGuardar> {
        self.con(|d| {
            if let Some(x) = d
                .mensajes
                .iter()
                .find(|x| x.id_externo.as_deref() == Some(m.id_externo.como_texto()))
            {
                return Ok((x.id, true));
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
        conversacion: ConversacionId,
        c: &NuevaCalificacion,
    ) -> Result<(), ErrorGuardar> {
        self.con(|d| {
            fila(d, empresa, conversacion).ok_or(ErrorGuardar::NoExiste)?;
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
        limite: u16,
    ) -> Result<Vec<MensajeParaEnviar>, ErrorAlmacen> {
        self.con(|d| {
            let mut dados = Vec::new();
            let ids: Vec<usize> = (0..d.salidas.len())
                .filter(|i| matches!(d.salidas[*i].estado, "pendiente" | "vencida"))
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
                    desde_linea: TELEFONO_LINEA.into(),
                    para_telefono: Some("+51987654321".into()),
                    tipo: "texto",
                    contenido: m.contenido.unwrap_or_default(),
                    plantilla: None,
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
        mensaje: MensajeId,
        c: &ConfirmacionDeEntrega,
    ) -> Result<Entrega, ErrorGuardar> {
        self.con(|d| {
            let pos = d
                .mensajes
                .iter()
                .position(|m| m.id == mensaje && m.autor == AutorMensaje::Equipo);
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
impl LeerLineas for Mundo {
    async fn lineas(&self, _: EmpresaId) -> Result<Vec<LineaVista>, ErrorAlmacen> {
        Ok(vec![LineaVista {
            id: LINEA,
            nombre: "Eventos".into(),
            telefono: TELEFONO_LINEA.into(),
            responsable: None,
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
        _: ConversacionId,
        _: Limite,
        _: Option<CursorMensajes>,
    ) -> Result<Option<ChatDetalleVista>, ErrorAlmacen> {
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
        _: Option<CanalId>,
    ) -> Result<Vec<PlantillaVista>, ErrorAlmacen> {
        Ok(Vec::new())
    }
}
