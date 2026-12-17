//! Lo que comparten las pruebas de chats (spec 017): una empresa con su número de WhatsApp, sus plantillas y una persona de
//! cada rol que importa, y atajos para pedir como el equipo y para que un contacto escriba. El número, las plantillas y las respuestas rápidas se
//! cargan directo en la base como dueño de las tablas (la app no puede escribirlas: las administra otra pieza).

use super::{agregar, app_con, correo, crear_empresa, keycloak, pedir_como};
use axum::Router;
use axum::http::{Method, StatusCode};
use conversaciones_application::{EntranteDeContacto, ErrorChats, RecibirMensajes};
use crm_api::MensajeriaDeChats;
use empresas_application::ServicioConsultasEmpresas;
use empresas_outbound::LecturaEmpresasPg;
use kernel::{CanalId, EmpresaId};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

/// Otro número de la misma empresa.
pub struct Numero {
    pub linea: Uuid,
    pub telefono: String,
}

/// Una empresa lista para probar chats.
pub struct Mundo {
    pub app: Router,
    /// El pool de `crm_app`, como la app.
    pub pool: PgPool,
    /// El pool del dueño de las tablas, solo para cargar datos que la app no escribe y para torcer lo que una prueba necesita.
    pub dueno: PgPool,
    pub empresa: String,
    pub linea: Uuid,
    pub telefono_linea: String,
    /// La recepción de mensajes de los contactos (sin ruta HTTP): el mismo servicio de mensajería de la app, sobre el mismo pool.
    pub mensajeria: Arc<MensajeriaDeChats>,
    pub plantilla: Uuid,
    pub plantilla_pendiente: Uuid,
    /// Una marca activa de la empresa (spec 026: la marca de un canal es de la empresa, la clave foránea no admite otra).
    pub marca: Uuid,
    /// Administrador, Atención al cliente (Ana), Coordinación de marketing (Luis), Gerencia y Marketing: su token y su id.
    pub admin: (String, Uuid),
    pub ana: (String, Uuid),
    pub luis: (String, Uuid),
    pub gerencia: (String, Uuid),
    pub marketing: (String, Uuid),
}

/// Un teléfono E.164 peruano distinto en cada llamada.
pub fn telefono() -> String {
    let n = Uuid::new_v4().as_u128() % 90_000_000 + 10_000_000;
    format!("+519{n}")
}

/// Un `id_externo` distinto en cada llamada.
pub fn externo() -> String {
    format!("wamid.{}", Uuid::new_v4().simple())
}

impl Mundo {
    /// Crea la empresa, su número, dos plantillas (una aprobada y una pendiente), una respuesta rápida y una persona de cada
    /// rol. `None` si no hay base de prueba y no se exige.
    pub async fn montar() -> Option<Self> {
        let (app, pool) = app_con(keycloak().await).await?;
        let url = std::env::var("TEST_DATABASE_URL_MIGRACIONES").ok()?;
        let dueno = plataforma::bd::conectar(&url, 2).await.unwrap();
        let empresa = crear_empresa(&app).await["id"].as_str().unwrap().to_owned();
        let mut personas = Vec::new();
        for rol in [
            "Administrador",
            "Atención al cliente",
            "Coordinación de marketing",
            "Gerencia",
            "Marketing",
        ] {
            let c = correo("chats");
            let id = agregar(&app, &empresa, &c, rol).await;
            personas.push((format!("persona:{c}"), Uuid::parse_str(&id).unwrap()));
        }
        let mut p = personas.into_iter();
        let (admin, ana, luis, gerencia, marketing) = (
            p.next().unwrap(),
            p.next().unwrap(),
            p.next().unwrap(),
            p.next().unwrap(),
            p.next().unwrap(),
        );
        let (estado, marca, _) = pedir_como(
            &app,
            Some(&admin.0),
            Method::POST,
            &format!("/v1/empresas/{empresa}/marcas"),
            Some(json!({"nombre": format!("Escuela {}", Uuid::new_v4().simple()), "nombre_corto": "ER", "color": "#c8102e"})),
        )
        .await;
        assert_eq!(estado, StatusCode::CREATED, "{marca}");
        let empresas = Arc::new(ServicioConsultasEmpresas::nuevo(LecturaEmpresasPg::nuevo(
            pool.clone(),
        )));
        let (contactos, _) = crm_api::servicios_de_contactos(&pool, &empresas);
        let mensajeria = crm_api::encolador_de_plantillas(&pool, &empresas, &contactos);
        let m = Self {
            app,
            pool,
            dueno,
            empresa,
            linea: Uuid::new_v4(),
            telefono_linea: telefono(),
            mensajeria,
            plantilla: Uuid::new_v4(),
            plantilla_pendiente: Uuid::new_v4(),
            marca: Uuid::parse_str(marca["id"].as_str().unwrap()).unwrap(),
            admin,
            ana,
            luis,
            gerencia,
            marketing,
        };
        m.cargar_numero().await;
        Some(m)
    }

    /// Carga como dueño el canal y la línea, las plantillas y una respuesta rápida de esta empresa.
    async fn cargar_numero(&self) {
        sembrar_numero(
            &self.dueno,
            &self.empresa,
            self.linea,
            &self.telefono_linea,
            self.plantilla,
            self.plantilla_pendiente,
        )
        .await;
    }
    /// Corre una sentencia como dueño de las tablas, fijada a la empresa (la seguridad por fila vale también para él).
    pub async fn sql(&self, sentencia: &str) {
        self.sql_en(&self.empresa, sentencia).await;
    }

    /// Una sola sentencia sin partirla por `;` (una función con cuerpo), como dueño y fijada a la empresa.
    pub async fn sql_una(&self, sentencia: &str) {
        let mut tx = plataforma::bd::transaccion_de(
            &self.dueno,
            kernel::EmpresaId::desde(Uuid::parse_str(&self.empresa).unwrap()),
        )
        .await
        .unwrap();
        sqlx::query(sqlx::AssertSqlSafe(sentencia.to_owned()))
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Lo mismo, fijado a otra empresa.
    pub async fn sql_en(&self, empresa: &str, sentencia: &str) {
        let mut tx = plataforma::bd::transaccion_de(
            &self.dueno,
            kernel::EmpresaId::desde(Uuid::parse_str(empresa).unwrap()),
        )
        .await
        .unwrap();
        // Una sentencia por consulta preparada: el texto no lleva `;` dentro de un valor.
        for una in sentencia.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            sqlx::query(sqlx::AssertSqlSafe(una.to_owned()))
                .execute(&mut *tx)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    }

    /// Un valor de la base como dueño, fijado a la empresa: una sola columna de una sola fila.
    pub async fn escalar<T>(&self, consulta: &str) -> T
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres> + Send + Unpin,
    {
        let mut tx = plataforma::bd::transaccion_de(
            &self.dueno,
            kernel::EmpresaId::desde(Uuid::parse_str(&self.empresa).unwrap()),
        )
        .await
        .unwrap();
        let v: (T,) = sqlx::query_as(sqlx::AssertSqlSafe(consulta.to_owned()))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        v.0
    }

    /// Ruta del equipo de esta empresa: `/v1/empresas/{e}/{resto}`.
    pub fn ruta(&self, resto: &str) -> String {
        format!("/v1/empresas/{}/{resto}", self.empresa)
    }

    /// Un pedido de una persona del equipo.
    pub async fn como(
        &self,
        token: &str,
        metodo: Method,
        resto: &str,
        cuerpo: Option<Value>,
    ) -> (StatusCode, Value) {
        let (s, v, _) = pedir_como(&self.app, Some(token), metodo, &self.ruta(resto), cuerpo).await;
        (s, v)
    }

    /// Un pedido de una persona de esta empresa a las rutas de OTRA empresa (`otra`): debe ser 404.
    pub async fn como_en(
        &self,
        otra: &Mundo,
        token: &str,
        metodo: Method,
        resto: &str,
        cuerpo: Option<Value>,
    ) -> (StatusCode, Value) {
        let (s, v, _) = pedir_como(&self.app, Some(token), metodo, &otra.ruta(resto), cuerpo).await;
        (s, v)
    }

    /// Da de alta, como dueño, un segundo número de esta empresa.
    pub async fn segundo_numero(&self) -> Numero {
        let n = Numero {
            linea: Uuid::new_v4(),
            telefono: telefono(),
        };
        let e = &self.empresa;
        self.sql(&format!(
            "INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo) VALUES ('{l}', '{e}', 'whatsapp', 'Escuela', 'ext-{l}');
             INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164) VALUES ('{e}', '{l}', '{t}')",
            l = n.linea, t = n.telefono
        ))
        .await;
        n
    }

    /// Un contacto escribe a un número de esta empresa: lo registra [`RecibirMensajes`], como lo hará la conexión con WhatsApp.
    /// Devuelve el error del caso de uso tal cual.
    pub async fn recibir_en(
        &self,
        linea: Uuid,
        telefono: &str,
        id_externo: &str,
        enviado_en: Option<OffsetDateTime>,
    ) -> Result<conversaciones_application::EntranteRegistrado, ErrorChats> {
        self.mensajeria
            .recibir_mensaje(
                EmpresaId::desde(Uuid::parse_str(&self.empresa).unwrap()),
                CanalId::desde(linea),
                EntranteDeContacto {
                    telefono_contacto: telefono.to_owned(),
                    tema: None,
                    tipo: "texto".into(),
                    contenido: Some("Hola".into()),
                    id_externo: id_externo.to_owned(),
                    enviado_en,
                },
            )
            .await
    }

    /// El contacto escribe al número de siempre (texto «Hola», con la hora que se diga o la de ahora): estado y cuerpo
    /// con la forma que daba la API vieja (`conversacion_id`, `mensaje_id`, `duplicado`, `chat_nuevo`).
    pub async fn entrante(
        &self,
        telefono: &str,
        id_externo: &str,
        enviado_en: Option<OffsetDateTime>,
    ) -> (StatusCode, Value) {
        match self
            .recibir_en(self.linea, telefono, id_externo, enviado_en)
            .await
        {
            Ok(r) => (
                if r.duplicado {
                    StatusCode::OK
                } else {
                    StatusCode::CREATED
                },
                json!({
                    "conversacion_id": r.conversacion.valor(), "mensaje_id": r.mensaje.valor(),
                    "duplicado": r.duplicado, "chat_nuevo": r.chat_nuevo,
                }),
            ),
            Err(e) => (StatusCode::UNPROCESSABLE_ENTITY, json!({"error": e.to_string()})),
        }
    }

    /// Abre un chat nuevo con un contacto nuevo y devuelve su id. Todo chat nuevo nace `esperando` a una persona.
    pub async fn chat_esperando(&self) -> String {
        let (s, v) = self.entrante(&telefono(), &externo(), None).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        v["conversacion_id"].as_str().unwrap().to_owned()
    }

    /// Abre un chat esperando y lo toma la persona dada (su token); devuelve el id del chat.
    pub async fn chat_de(&self, token: &str) -> String {
        let c = self.chat_esperando().await;
        let (s, v) = self
            .como(token, Method::POST, &format!("conversaciones/{c}/tomar"), None)
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        c
    }

    /// Cuántas filas tiene la tabla del módulo para esta empresa con esa condición.
    pub async fn contar(&self, tabla: &str, donde: &str) -> i64 {
        self.escalar(&format!(
            "SELECT count(*) FROM conversaciones.{tabla} WHERE {donde}"
        ))
        .await
    }
}

/// Carga como dueño de las tablas el número de una empresa (canal y línea), sus dos plantillas (una aprobada y una pendiente),
/// un uso y una respuesta rápida. La app no puede escribirlos: los administra otra pieza.
pub async fn sembrar_numero(
    dueno: &PgPool,
    empresa: &str,
    linea: Uuid,
    telefono: &str,
    plantilla: Uuid,
    pendiente: Uuid,
) {
    let e = empresa;
    let sentencias = [
            format!(
                "INSERT INTO conversaciones.canales (id, empresa_id, plataforma, nombre, id_externo)
                 VALUES ('{l}', '{e}', 'whatsapp', 'Eventos', 'ext-{l}')",
                l = linea
            ),
            format!(
                "INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164)
                 VALUES ('{e}', '{l}', '{t}')",
                l = linea,
                t = telefono
            ),
            format!("INSERT INTO conversaciones.linea_usos VALUES ('{e}', '{}', 'Eventos')", linea),
            format!(
                "INSERT INTO conversaciones.plantillas (id, empresa_id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta)
                 VALUES ('{p}', '{e}', '{l}', 'seguimiento', 'es', 'utilidad', 'Hola, ¿sigues interesada?', 'aprobada'),
                        ('{q}', '{e}', '{l}', 'borrador', 'es', 'marketing', 'Oferta', 'pendiente')",
                p = plantilla,
                q = pendiente,
                l = linea
            ),
            format!(
                "INSERT INTO conversaciones.respuestas_rapidas (empresa_id, titulo, texto)
                 VALUES ('{e}', 'Medios de pago', 'Puedes pagar por Yape o transferencia.')"
            ),
        ];
    let mut tx =
        plataforma::bd::transaccion_de(dueno, kernel::EmpresaId::desde(Uuid::parse_str(empresa).unwrap()))
            .await
            .unwrap();
    for s in sentencias {
        sqlx::query(sqlx::AssertSqlSafe(s))
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}
