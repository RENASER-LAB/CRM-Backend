//! Lado de las consultas del adaptador de chats: SQL directo que arma las vistas, sin pasar por las entidades del dominio.
//! Cada lectura corre en una transacción fijada a su empresa ([`transaccion_de`]), con la misma seguridad por fila que la
//! escritura. Implementa [`LeerLineas`], [`LeerCanales`] y la API pública [`ConsultaCanales`], [`LeerBandeja`], [`LeerChat`],
//! [`LeerRespuestasRapidas`], [`LeerPlantillas`] y la consulta de la auditoría. No escribe nada (lo vigila
//! `architecture-tests`); lo que cambia datos está en `escritura.rs`.

use crate::auditoria::SQL_LEER;
use crate::filas::{FilaCanal, FilaLinea, FilaPlantilla, corrupto};
use conversaciones_api::{CanalPublico, ConsultaCanales, TOPE_DE_CANALES};
use conversaciones_application::ports::outbound::{
    FiltroCanales, FiltroLectura, LeerBandeja, LeerCanales, LeerChat, LeerLineas, LeerPlantillas,
    LeerRespuestasRapidas, MarcaDelChat,
};
use conversaciones_application::{
    CanalVista, ChatDetalleVista, ChatResumenVista, LineaVista, MensajeVista, NotaVista, PaseVista,
    PlantillaVista, RespuestaRapidaVista,
};
use conversaciones_domain::{
    AutorMensaje, Busqueda, CON_TILDE, CursorMensajes, DestinoPase, EstadoConversacion, EstadoEntrega,
    MotivoCierre, SIN_TILDE, Tema, TipoMensaje,
};
use kernel::{
    CanalId, ConsultaAuditoria, ContactoId, ConversacionId, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite,
    MarcaId, MarcasVisibles, MensajeId, PlantillaId, RegistroAuditoria, UsuarioId, Version,
};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántas notas de la persona trae el detalle de un chat.
const NOTAS_EN_EL_DETALLE: i64 = 50;
/// Cuántas respuestas rápidas o plantillas trae su lista.
const TOPE_DE_LISTAS: i64 = 200;

/// Los canales de la empresa de cualquier plataforma, por plataforma y nombre, con el filtro (`$2` la plataforma, `$3` la marca) y
/// el tope (`$4`).
const SQL_CANALES: &str = concat!(
    "SELECT ",
    columnas_canal!(),
    " FROM conversaciones.canales WHERE empresa_id = $1
      AND ($2::text IS NULL OR plataforma = $2) AND ($3::uuid IS NULL OR marca_id = $3)
    ORDER BY plataforma, nombre, id LIMIT $4"
);
/// Los canales de una marca, por nombre, con el tope (`$3`): lo que lee [`ConsultaCanales::de_marca`].
const SQL_CANALES_DE_MARCA: &str = concat!(
    "SELECT ",
    columnas_canal!(),
    " FROM conversaciones.canales WHERE empresa_id = $1 AND marca_id = $2 ORDER BY nombre, id LIMIT $3"
);
/// Un canal de la empresa: lo que lee [`ConsultaCanales::canal`].
const SQL_CANAL: &str = concat!(
    "SELECT ",
    columnas_canal!(),
    " FROM conversaciones.canales WHERE empresa_id = $1 AND id = $2"
);

/// Los números de la empresa, cada uno con sus usos y cuántos chats esperan en él, por nombre.
/// Solo los sin marca y los de las marcas que ve quien pregunta (`$2`, nulo si ve todas).
const SQL_LINEAS: &str = linea_sql!(
    "AND ",
    marcas_sql!("c.marca_id", "$2"),
    " ORDER BY c.nombre, l.canal_id"
);

/// La bandeja: filtra por número, estado y búsqueda (los dígitos solo miran el teléfono; el texto, el nombre sin mayúsculas ni
/// tildes, con `strpos`: nada de comodines), pone el puesto de cada estado, pagina por cursor y, solo para la página, cuenta lo
/// que no se ha leído. Solo trae chats de canales sin marca o de las marcas que ve quien pregunta (`$12`, nulo si ve todas).
const SQL_BANDEJA: &str = concat!(
    "SELECT b.id, b.contacto_id, b.contacto_nombre, b.contacto_telefono, b.canal_id, b.tema, b.estado,
        b.asesor_id, b.motivo_cierre, b.ultimo_mensaje_en,
        (SELECT count(*) FROM conversaciones.mensajes m
         WHERE m.empresa_id = b.empresa_id AND m.conversacion_id = b.id AND m.autor_tipo = 'contacto'
           AND m.enviado_en > COALESCE(b.leida_hasta, '-infinity'::timestamptz)) AS no_leidos
    FROM (
        SELECT c.*, CASE c.estado WHEN 'esperando' THEN 0 WHEN 'equipo' THEN 1 ELSE 2 END AS rango
        FROM conversaciones.conversaciones c
        LEFT JOIN conversaciones.canales ca ON ca.empresa_id = c.empresa_id AND ca.id = c.canal_id
        WHERE c.empresa_id = $1
          AND ($2::uuid IS NULL OR c.canal_id = $2)
          AND ($3::text IS NULL OR c.estado = $3)
          AND ($4::text IS NULL OR strpos(regexp_replace(COALESCE(c.contacto_telefono, ''), '\\D', '', 'g'), $4) > 0)
          AND ($5::text IS NULL OR strpos(translate(lower(COALESCE(c.contacto_nombre, '')), $6, $7), $5) > 0)
          AND ",
    marcas_sql!("ca.marca_id", "$12"),
    "
    ) b
    WHERE ($8::integer IS NULL OR b.rango > $8
           OR (b.rango = $8 AND (b.ultimo_mensaje_en, b.id) < ($9::timestamptz, $10::uuid)))
    ORDER BY b.rango, b.ultimo_mensaje_en DESC, b.id DESC
    LIMIT $11"
);

/// La cabecera de un chat, con el responsable de su número y lo que no se ha leído. Si el número es de una marca que no ve quien
/// pregunta (`$3`, nulo si ve todas), no devuelve nada: el chat no existe para esa persona.
const SQL_CHAT: &str = concat!(
    "SELECT c.id, c.contacto_id, c.contacto_nombre, c.contacto_telefono, c.canal_id, c.tema, c.estado,
        c.asesor_id, c.motivo_cierre, c.ultimo_mensaje_en, c.version, c.iniciada_en, c.cerrada_en,
        c.ultimo_mensaje_contacto_en, l.responsable_id,
        (SELECT count(*) FROM conversaciones.mensajes m
         WHERE m.empresa_id = c.empresa_id AND m.conversacion_id = c.id AND m.autor_tipo = 'contacto'
           AND m.enviado_en > COALESCE(c.leida_hasta, '-infinity'::timestamptz)) AS no_leidos
    FROM conversaciones.conversaciones c
    LEFT JOIN conversaciones.lineas_whatsapp l ON l.empresa_id = c.empresa_id AND l.canal_id = c.canal_id
    LEFT JOIN conversaciones.canales ca ON ca.empresa_id = c.empresa_id AND ca.id = c.canal_id
    WHERE c.empresa_id = $1 AND c.id = $2 AND ",
    marcas_sql!("ca.marca_id", "$3")
);

/// La marca del canal de un chat, solo si el chat es de la empresa y de un canal sin marca o de las marcas que ve quien pregunta
/// (`$3`, nulo si ve todas). Sin fila, el chat no existe para esa persona.
const SQL_MARCA_DEL_CHAT: &str = concat!(
    "SELECT ca.marca_id
    FROM conversaciones.conversaciones c
    LEFT JOIN conversaciones.canales ca ON ca.empresa_id = c.empresa_id AND ca.id = c.canal_id
    WHERE c.empresa_id = $1 AND c.id = $2 AND ",
    marcas_sql!("ca.marca_id", "$3")
);

/// Una página de mensajes de un chat: los más nuevos anteriores al cursor, con uno de más para saber si hay otra página.
const SQL_MENSAJES: &str =
    "SELECT id, autor_tipo, autor_id, desde, tipo, contenido, plantilla_id, estado_entrega, enviado_en
    FROM conversaciones.mensajes
    WHERE empresa_id = $1 AND conversacion_id = $2
      AND ($3::timestamptz IS NULL OR (enviado_en, id) < ($3::timestamptz, $4::uuid))
    ORDER BY enviado_en DESC, id DESC LIMIT $5";

/// El último pase a la cola de espera (lo que ya estaba guardado: hoy nada crea pases así) y el último entre personas del equipo.
const SQL_PASES: &str = "SELECT DISTINCT ON (destino) destino, de_id, a_id, motivo, resumen, creado_en
    FROM conversaciones.conversacion_pases
    WHERE empresa_id = $1 AND conversacion_id = $2 AND destino IN ('cola', 'persona')
    ORDER BY destino, creado_en DESC, id DESC";

/// Las notas de un contacto (`$2`) hasta `$4`, solo las escritas desde un chat cuyo canal no tiene marca o es de las marcas que ve
/// quien pregunta (`$3`, nulo si ve todas; 028-R8): la marca de la nota es la del chat donde se escribió, no la del contacto.
const SQL_NOTAS: &str = concat!(
    "SELECT n.id, n.autor_id, n.texto, n.creado_en
    FROM conversaciones.notas n
    JOIN conversaciones.conversaciones c ON c.empresa_id = n.empresa_id AND c.id = n.conversacion_id
    LEFT JOIN conversaciones.canales ca ON ca.empresa_id = c.empresa_id AND ca.id = c.canal_id
    WHERE n.empresa_id = $1 AND n.contacto_id = $2 AND ",
    marcas_sql!("ca.marca_id", "$3"),
    "
    ORDER BY n.creado_en DESC, n.id DESC LIMIT $4"
);

/// Las plantillas de la empresa, de un número o de todos (`$2`), hasta `$3`, solo de números sin marca o de las marcas que ve quien
/// pregunta (`$4`, nulo si ve todas).
const SQL_PLANTILLAS: &str = concat!(
    "SELECT p.id, p.canal_id, p.nombre, p.idioma, p.categoria, p.cuerpo, p.estado_meta, p.version
     FROM conversaciones.plantillas p
     LEFT JOIN conversaciones.canales ca ON ca.empresa_id = p.empresa_id AND ca.id = p.canal_id
     WHERE p.empresa_id = $1 AND ($2::uuid IS NULL OR p.canal_id = $2) AND ",
    marcas_sql!("ca.marca_id", "$4"),
    "
     ORDER BY p.nombre, p.idioma, p.id LIMIT $3"
);

/// Lectura de chats en PostgreSQL.
#[derive(Clone)]
pub struct LecturaChatsPg {
    pool: PgPool,
}

impl LecturaChatsPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct FilaResumen {
    id: Uuid,
    contacto_id: Uuid,
    contacto_nombre: Option<String>,
    contacto_telefono: Option<String>,
    canal_id: Uuid,
    tema: String,
    estado: String,
    asesor_id: Option<Uuid>,
    motivo_cierre: Option<String>,
    ultimo_mensaje_en: OffsetDateTime,
    no_leidos: i64,
}

impl FilaResumen {
    /// Pasa la fila a la vista; un estado, un tema o un motivo fuera de la lista no pueden salir de la tabla (sus
    /// restricciones lo impiden): si pasan, es una falla interna.
    fn a_vista(self) -> Result<ChatResumenVista, ErrorAlmacen> {
        Ok(ChatResumenVista {
            id: ConversacionId::desde(self.id),
            contacto_id: ContactoId::desde(self.contacto_id),
            contacto_nombre: self.contacto_nombre,
            contacto_telefono: self.contacto_telefono,
            linea_id: CanalId::desde(self.canal_id),
            tema: Tema::desde_texto(&self.tema).map_err(corrupto)?,
            estado: EstadoConversacion::desde_texto(&self.estado).map_err(corrupto)?,
            asesor: self.asesor_id.map(UsuarioId::desde),
            motivo_cierre: self
                .motivo_cierre
                .as_deref()
                .map(MotivoCierre::desde_texto)
                .transpose()
                .map_err(corrupto)?,
            ultimo_mensaje_en: self.ultimo_mensaje_en,
            no_leidos: self.no_leidos,
        })
    }
}

#[derive(FromRow)]
struct FilaCabecera {
    #[sqlx(flatten)]
    resumen: FilaResumen,
    version: i32,
    iniciada_en: OffsetDateTime,
    cerrada_en: Option<OffsetDateTime>,
    ultimo_mensaje_contacto_en: Option<OffsetDateTime>,
    responsable_id: Option<Uuid>,
}

#[derive(FromRow)]
struct FilaMensaje {
    id: Uuid,
    autor_tipo: String,
    autor_id: Option<Uuid>,
    desde: Option<String>,
    tipo: String,
    contenido: Option<String>,
    plantilla_id: Option<Uuid>,
    estado_entrega: Option<String>,
    enviado_en: OffsetDateTime,
}

impl FilaMensaje {
    /// Pasa la fila a la vista, comprobando las listas cerradas.
    fn a_vista(self) -> Result<MensajeVista, ErrorAlmacen> {
        Ok(MensajeVista {
            id: MensajeId::desde(self.id),
            autor: AutorMensaje::desde_texto(&self.autor_tipo).map_err(corrupto)?,
            autor_id: self.autor_id.map(UsuarioId::desde),
            desde: self.desde,
            tipo: TipoMensaje::desde_texto(&self.tipo).map_err(corrupto)?,
            contenido: self.contenido,
            plantilla_id: self.plantilla_id.map(PlantillaId::desde),
            estado_entrega: self
                .estado_entrega
                .as_deref()
                .map(EstadoEntrega::desde_texto)
                .transpose()
                .map_err(corrupto)?,
            enviado_en: self.enviado_en,
        })
    }
}

#[derive(FromRow)]
struct FilaPase {
    destino: String,
    de_id: Option<Uuid>,
    a_id: Option<Uuid>,
    motivo: String,
    resumen: Option<String>,
    creado_en: OffsetDateTime,
}

impl FilaPase {
    /// Pasa la fila a la vista.
    fn a_vista(self) -> Result<PaseVista, ErrorAlmacen> {
        Ok(PaseVista {
            de: self.de_id.map(UsuarioId::desde),
            a: self.a_id.map(UsuarioId::desde),
            destino: DestinoPase::desde_texto(&self.destino).map_err(corrupto)?,
            motivo: self.motivo,
            resumen: self.resumen,
            creado_en: self.creado_en,
        })
    }
}

impl LeerCanales for LecturaChatsPg {
    /// Los canales con [`SQL_CANALES`], en una transacción fijada a la empresa, hasta [`TOPE_DE_CANALES`].
    async fn canales(&self, empresa: EmpresaId, f: FiltroCanales) -> Result<Vec<CanalVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaCanal> = sqlx::query_as(SQL_CANALES)
            .bind(empresa.valor())
            .bind(f.plataforma.map(|p| p.codigo()))
            .bind(f.marca.map(MarcaId::valor))
            .bind(TOPE_DE_CANALES as i64)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaCanal::a_vista).collect()
    }
}

impl ConsultaCanales for LecturaChatsPg {
    /// Los canales de la marca con [`SQL_CANALES_DE_MARCA`]: UNA sentencia en una transacción fijada a la empresa; los de otra
    /// empresa no salen (la seguridad por fila y el filtro por empresa). Hasta [`TOPE_DE_CANALES`].
    async fn de_marca(&self, empresa: EmpresaId, marca: MarcaId) -> Result<Vec<CanalPublico>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaCanal> = sqlx::query_as(SQL_CANALES_DE_MARCA)
            .bind(empresa.valor())
            .bind(marca.valor())
            .bind(TOPE_DE_CANALES as i64)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| f.a_vista().map(CanalVista::a_publico))
            .collect()
    }

    /// Los canales de la empresa con [`SQL_CANALES`], sin filtro: UNA sentencia en una transacción fijada a la empresa.
    async fn de_empresa(&self, empresa: EmpresaId) -> Result<Vec<CanalPublico>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaCanal> = sqlx::query_as(SQL_CANALES)
            .bind(empresa.valor())
            .bind(None::<&str>)
            .bind(None::<uuid::Uuid>)
            .bind(TOPE_DE_CANALES as i64)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| f.a_vista().map(CanalVista::a_publico))
            .collect()
    }

    /// Un canal con [`SQL_CANAL`]; `None` si no es de la empresa.
    async fn canal(&self, empresa: EmpresaId, canal: CanalId) -> Result<Option<CanalPublico>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaCanal> = sqlx::query_as(SQL_CANAL)
            .bind(empresa.valor())
            .bind(canal.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(|f| f.a_vista().map(CanalVista::a_publico)).transpose()
    }
}

impl LeerLineas for LecturaChatsPg {
    /// Los números con [`SQL_LINEAS`], en una transacción fijada a la empresa, solo los de las marcas que ve quien pregunta.
    async fn lineas(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
    ) -> Result<Vec<LineaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaLinea> = sqlx::query_as(SQL_LINEAS)
            .bind(empresa.valor())
            .bind(marcas.como_filtro())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas.into_iter().map(LineaVista::from).collect())
    }
}

impl LeerBandeja for LecturaChatsPg {
    /// Una página de la bandeja con [`SQL_BANDEJA`]: hasta `limite + 1` chats. Los dígitos se buscan en el teléfono y el
    /// texto en el nombre, ya normalizado, con las mismas listas de tildes que el dominio.
    async fn bandeja(
        &self,
        empresa: EmpresaId,
        f: &FiltroLectura,
    ) -> Result<Vec<ChatResumenVista>, ErrorAlmacen> {
        let (digitos, nombre) = match &f.busqueda {
            Some(Busqueda::Digitos(d)) => (Some(d.as_str()), None),
            Some(Busqueda::Nombre(n)) => (None, Some(n.as_str())),
            None => (None, None),
        };
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaResumen> = sqlx::query_as(SQL_BANDEJA)
            .bind(empresa.valor())
            .bind(f.linea.map(CanalId::valor))
            .bind(f.estado.map(EstadoConversacion::codigo))
            .bind(digitos)
            .bind(nombre)
            .bind(CON_TILDE)
            .bind(SIN_TILDE)
            .bind(f.despues.map(|c| i32::from(c.rango)))
            .bind(f.despues.map(|c| c.ultimo_mensaje_en))
            .bind(f.despues.map(|c| c.id.valor()))
            .bind(i64::from(f.limite.valor()) + 1)
            .bind(f.marcas.como_filtro())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaResumen::a_vista).collect()
    }
}

impl LeerChat for LecturaChatsPg {
    /// En una transacción fijada a la empresa: la cabecera ([`SQL_CHAT`], que no devuelve el chat de una marca que no se ve) y, si existe, una página de mensajes, sus
    /// pases y las notas de la persona (solo las escritas desde chats de las marcas que ve quien pregunta, [`SQL_NOTAS`]). Los mensajes salen en orden de lectura (el más antiguo
    /// primero); si había uno de más, `anteriores` apunta al más antiguo que se devuelve.
    async fn chat(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        chat: ConversacionId,
        mensajes: Limite,
        antes: Option<CursorMensajes>,
    ) -> Result<Option<ChatDetalleVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cabecera: Option<FilaCabecera> = sqlx::query_as(SQL_CHAT)
            .bind(empresa.valor())
            .bind(chat.valor())
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let Some(cabecera) = cabecera else {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(None);
        };
        let contacto = cabecera.resumen.contacto_id;
        let mut filas: Vec<FilaMensaje> = sqlx::query_as(SQL_MENSAJES)
            .bind(empresa.valor())
            .bind(chat.valor())
            .bind(antes.map(|c| c.enviado_en))
            .bind(antes.map(|c| c.id.valor()))
            .bind(i64::from(mensajes.valor()) + 1)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let pases: Vec<FilaPase> = sqlx::query_as(SQL_PASES)
            .bind(empresa.valor())
            .bind(chat.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let notas: Vec<(Uuid, Uuid, String, OffsetDateTime)> = sqlx::query_as(SQL_NOTAS)
            .bind(empresa.valor())
            .bind(contacto)
            .bind(marcas.como_filtro())
            .bind(NOTAS_EN_EL_DETALLE)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;

        let hay_mas = filas.len() > usize::from(mensajes.valor());
        filas.truncate(usize::from(mensajes.valor()));
        let anteriores = hay_mas
            .then(|| {
                filas.last().map(|m| CursorMensajes {
                    enviado_en: m.enviado_en,
                    id: MensajeId::desde(m.id),
                })
            })
            .flatten();
        let mut mensajes: Vec<MensajeVista> = filas
            .into_iter()
            .map(FilaMensaje::a_vista)
            .collect::<Result<_, _>>()?;
        mensajes.reverse();
        let mut pase = None;
        let mut pase_entre_asesores = None;
        for p in pases {
            let vista = p.a_vista()?;
            match vista.destino {
                DestinoPase::Cola => pase = Some(vista),
                _ => pase_entre_asesores = Some(vista),
            }
        }
        let resumen = cabecera.resumen.a_vista()?;
        Ok(Some(ChatDetalleVista {
            resumen,
            version: Version(cabecera.version),
            iniciada_en: cabecera.iniciada_en,
            cerrada_en: cabecera.cerrada_en,
            ultimo_mensaje_contacto_en: cabecera.ultimo_mensaje_contacto_en,
            responsable_de_la_linea: cabecera.responsable_id.map(UsuarioId::desde),
            mensajes,
            anteriores,
            pase,
            pase_entre_asesores,
            notas: notas
                .into_iter()
                .map(|(id, autor, texto, creado_en)| NotaVista {
                    id,
                    autor: UsuarioId::desde(autor),
                    texto,
                    creado_en,
                })
                .collect(),
        }))
    }

    /// La marca del canal del chat con [`SQL_MARCA_DEL_CHAT`], en una transacción fijada a la empresa: UNA sentencia que ya deja
    /// fuera el chat de una marca que no se ve (`None`).
    async fn marca_del_chat(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        chat: ConversacionId,
    ) -> Result<Option<MarcaDelChat>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(Option<Uuid>,)> = sqlx::query_as(SQL_MARCA_DEL_CHAT)
            .bind(empresa.valor())
            .bind(chat.valor())
            .bind(marcas.como_filtro())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|(marca,)| MarcaDelChat {
            marca: marca.map(MarcaId::desde),
        }))
    }
}

impl LeerRespuestasRapidas for LecturaChatsPg {
    /// Hasta [`TOPE_DE_LISTAS`] respuestas rápidas de la empresa, por título.
    async fn respuestas_rapidas(
        &self,
        empresa: EmpresaId,
    ) -> Result<Vec<RespuestaRapidaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<(Uuid, String, String, i32)> = sqlx::query_as(
            "SELECT id, titulo, texto, version FROM conversaciones.respuestas_rapidas WHERE empresa_id = $1
             ORDER BY titulo, id LIMIT $2",
        )
        .bind(empresa.valor())
        .bind(TOPE_DE_LISTAS)
        .fetch_all(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(|(id, titulo, texto, version)| RespuestaRapidaVista {
                id,
                titulo,
                texto,
                version: Version(version),
            })
            .collect())
    }
}

impl LeerPlantillas for LecturaChatsPg {
    /// Hasta [`TOPE_DE_LISTAS`] plantillas de la empresa, de un número o de todos, por nombre; solo de números sin marca o de las
    /// marcas que ve quien pregunta.
    async fn plantillas(
        &self,
        empresa: EmpresaId,
        marcas: &MarcasVisibles,
        linea: Option<CanalId>,
    ) -> Result<Vec<PlantillaVista>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaPlantilla> = sqlx::query_as(SQL_PLANTILLAS)
            .bind(empresa.valor())
            .bind(linea.map(CanalId::valor))
            .bind(TOPE_DE_LISTAS)
            .bind(marcas.como_filtro())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(filas
            .into_iter()
            .map(
                |(id, canal, nombre, idioma, categoria, cuerpo, estado_meta, version)| PlantillaVista {
                    id: PlantillaId::desde(id),
                    linea_id: CanalId::desde(canal),
                    nombre,
                    idioma,
                    categoria,
                    cuerpo,
                    estado_meta,
                    version: Version(version),
                },
            )
            .collect())
    }
}

impl ConsultaAuditoria for LecturaChatsPg {
    /// Una página de `conversaciones.auditoria` con [`plataforma::auditoria::leer`], en una transacción fijada a la empresa.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}

impl conversaciones_api::UbicarCanal for LecturaChatsPg {
    /// La función de la 0007 devuelve solo los ids de la cuenta exacta, sin abrir el resto de canales.
    async fn empresa_del_canal(
        &self,
        plataforma: conversaciones_api::Plataforma,
        externo: &str,
    ) -> Result<Option<(EmpresaId, CanalId)>, ErrorAlmacen> {
        let ids: Option<(Uuid, Uuid)> =
            sqlx::query_as("SELECT empresa_id, canal_id FROM conversaciones.empresa_del_canal($1, $2)")
                .bind(plataforma.codigo())
                .bind(externo)
                .fetch_optional(&self.pool)
                .await
                .map_err(error_almacen)?;
        Ok(ids.map(|(e, c)| (EmpresaId::desde(e), CanalId::desde(c))))
    }
}
