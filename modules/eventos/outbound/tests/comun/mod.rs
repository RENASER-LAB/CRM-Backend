//! Lo que comparten las pruebas de integración de eventos: la base de prueba migrada, una empresa con sus datos de apoyo (marca,
//! persona, contactos, lead, plantilla) y una implementación de prueba de [`VentasEnTransaccion`] que escribe lo mínimo de ventas
//! con SQL del dueño de la prueba (producción lo hace `apps/api` con las funciones de ventas; eventos nunca escribe en ventas).
#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use eventos_application::{
    CargarInscripcion, EventoCreado, GuardarEspera, GuardarEvento, GuardarInscripcion, NuevoEvento,
    NuevoProducto, RecordatorioAProgramar,
};
use eventos_domain::{Cupos, FechaEvento, Modalidad, NuevaFecha, recordatorios_iniciales};
use eventos_outbound::{CambioDeProducto, EscrituraEventosPg, LecturaEventosPg, VentasEnTransaccion};
use kernel::{Autor, ContactoId, EmpresaId, MarcaId, PlantillaId, UsuarioId};
use plataforma::bd;
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;
use ventas_api::{
    ErrorVentasApi, NuevoProductoDeEvento, PedidoCreado, PedidoNuevo, ProductoId as ProductoVentas,
};

pub struct Bases {
    pub app: PgPool,
    pub dueno: PgPool,
}

/// Las dos bases (crm_app y el dueño) con todas las migraciones ya corridas; `None` si no hay base y no se exige.
pub async fn bases() -> Option<Bases> {
    let (Ok(url), Ok(url_dueno)) = (
        std::env::var("TEST_DATABASE_URL"),
        std::env::var("TEST_DATABASE_URL_MIGRACIONES"),
    ) else {
        assert!(
            std::env::var("EXIGIR_BD").is_err(),
            "faltan las URL de la base de prueba y EXIGIR_BD=1 las exige"
        );
        eprintln!("sin base de prueba: se salta la prueba de integración");
        return None;
    };
    let dueno = bd::conectar_para_migrar(&url_dueno).await.unwrap();
    bd::migrar(
        &dueno,
        empresas_outbound::migraciones(),
        empresas_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        usuarios_outbound::migraciones(),
        usuarios_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        contactos_outbound::migraciones(),
        contactos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar(
        &dueno,
        archivos_outbound::migraciones(),
        archivos_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    // Seguimiento 0007 apunta a publicaciones y conversaciones: en una base nueva van antes, como en `migrar` (apps/api).
    bd::migrar(
        &dueno,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        &dueno,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
        publicaciones_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        &dueno,
        seguimiento_outbound::migraciones(),
        seguimiento_outbound::ESQUEMA,
        seguimiento_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    bd::migrar(&dueno, ventas_outbound::migraciones(), ventas_outbound::ESQUEMA)
        .await
        .unwrap();
    bd::migrar(&dueno, eventos_outbound::migraciones(), eventos_outbound::ESQUEMA)
        .await
        .unwrap();
    Some(Bases {
        app: bd::conectar(&url, 20).await.unwrap(),
        dueno,
    })
}

/// Una empresa con lo que las tablas de eventos necesitan.
pub struct Entorno {
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub persona: UsuarioId,
    /// Contactos de prueba (los primeros son los que se inscriben).
    pub contactos: Vec<ContactoId>,
    /// Un lead del contacto 0 y otro del contacto 1.
    pub leads: [Uuid; 2],
    pub plantilla: PlantillaId,
}

/// Crea una empresa nueva con su marca, una persona, `n` contactos, dos leads y una plantilla de WhatsApp (el slug y los correos
/// no chocan con otras pruebas en paralelo).
pub async fn entorno(b: &Bases, n: usize) -> Entorno {
    let sufijo = Uuid::new_v4().simple().to_string();
    let empresa_id: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(format!("eventos-{}", &sufijo[..12]))
            .fetch_one(&b.app)
            .await
            .unwrap();
    let mut tx = bd::transaccion_de(&b.dueno, EmpresaId::desde(empresa_id))
        .await
        .unwrap();
    let marca: Uuid = sqlx::query_scalar(
        "INSERT INTO empresas.marcas (empresa_id, nombre, nombre_corto, color) VALUES ($1, 'Escuela', 'ESC', '#c8102e') RETURNING id",
    )
    .bind(empresa_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let rol: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.roles (empresa_id, nombre) VALUES ($1, 'Rol de prueba') RETURNING id",
    )
    .bind(empresa_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let usuario: Uuid = sqlx::query_scalar(
        "INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, 'Persona') RETURNING id",
    )
    .bind(format!("e-{}@prueba.example", &sufijo[..12]))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, 'Persona')")
        .bind(empresa_id)
        .bind(usuario)
        .bind(rol)
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut contactos = Vec::new();
    for i in 0..n {
        let c: Uuid = sqlx::query_scalar(
            "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, $2) RETURNING id",
        )
        .bind(empresa_id)
        .bind(format!("Contacto {i}"))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        contactos.push(ContactoId::desde(c));
    }
    let mut leads = [Uuid::nil(); 2];
    for (i, lead) in leads.iter_mut().enumerate() {
        *lead = sqlx::query_scalar(
            "INSERT INTO seguimiento.leads (empresa_id, contacto_id, origen) VALUES ($1, $2, 'landing') RETURNING id",
        )
        .bind(empresa_id)
        .bind(contactos[i.min(contactos.len() - 1)].valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    }
    let canal: Uuid = sqlx::query_scalar(
        "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo) VALUES ($1, 'whatsapp', 'Línea', $2) RETURNING id",
    )
    .bind(empresa_id)
    .bind(&sufijo)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164) VALUES ($1, $2, $3)")
        .bind(empresa_id)
        .bind(canal)
        .bind(format!("+519{}", sufijo.chars().filter(char::is_ascii_digit).chain("00000000".chars()).take(8).collect::<String>()))
        .execute(&mut *tx)
        .await
        .unwrap();
    let plantilla: Uuid = sqlx::query_scalar(
        "INSERT INTO conversaciones.plantillas (empresa_id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta)
         VALUES ($1, $2, 'recordatorio', 'es', 'utilidad', 'Hola', 'aprobada') RETURNING id",
    )
    .bind(empresa_id)
    .bind(canal)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Entorno {
        empresa: EmpresaId::desde(empresa_id),
        marca: MarcaId::desde(marca),
        persona: UsuarioId::desde(usuario),
        contactos,
        leads,
        plantilla: PlantillaId::desde(plantilla),
    }
}

/// La implementación de prueba de [`VentasEnTransaccion`]: llama a las funciones de ventas que reciben la transacción abierta
/// (`apps/api` hará lo mismo). Solo cambiar el nombre o el precio usa SQL de prueba, porque ventas aún no lo ofrece.
#[derive(Clone, Copy, Default)]
pub struct VentasDePrueba;

impl VentasEnTransaccion for VentasDePrueba {
    async fn crear_producto_de_evento(
        &self,
        t: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        p: NuevoProductoDeEvento,
    ) -> Result<ProductoVentas, ErrorVentasApi> {
        ventas_outbound::crear_producto_de_evento_en(t, autor, empresa, &p).await
    }

    async fn cambiar_producto(
        &self,
        t: &mut PgConnection,
        empresa: EmpresaId,
        _autor: &Autor,
        c: &CambioDeProducto,
    ) -> Result<(), ErrorVentasApi> {
        let n = sqlx::query(
            "UPDATE ventas.productos SET nombre = COALESCE($3, nombre), precio = COALESCE($4::bigint::numeric / 100, precio)
             WHERE empresa_id = $1 AND id = $2",
        )
        .bind(empresa.valor())
        .bind(c.producto.valor())
        .bind(c.nombre.as_ref().map(|(_, nuevo)| nuevo.clone()))
        .bind(c.precio_centimos.map(|(_, nuevo)| nuevo))
        .execute(&mut *t)
        .await
        .map_err(|_| ErrorVentasApi::NoExiste("el producto"))?
        .rows_affected();
        if n == 0 {
            Err(ErrorVentasApi::NoExiste("el producto"))
        } else {
            Ok(())
        }
    }

    async fn crear_pedido(
        &self,
        t: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        p: PedidoNuevo,
    ) -> Result<PedidoCreado, ErrorVentasApi> {
        ventas_outbound::crear_pedido_en(t, autor, empresa, &p).await
    }

    async fn anular_pedido_del_item(
        &self,
        t: &mut PgConnection,
        empresa: EmpresaId,
        autor: &Autor,
        item: ventas_api::ItemPedidoId,
    ) -> Result<(), ErrorVentasApi> {
        ventas_outbound::anular_pedido_del_item_en(t, autor, empresa, item).await
    }
}

pub type Escritura = EscrituraEventosPg<VentasDePrueba>;

/// Los adaptadores reales sobre el pool de `crm_app`.
pub fn escritura(b: &Bases) -> Escritura {
    EscrituraEventosPg::nuevo(b.app.clone(), VentasDePrueba)
}

pub fn lectura(b: &Bases) -> LecturaEventosPg {
    LecturaEventosPg::nuevo(b.app.clone())
}

/// El autor de los cambios de prueba.
pub fn autor() -> Autor {
    Autor::sistema()
}

/// Un instante fijo (2026-12-01 14:00 UTC) y su desplazamiento en horas.
pub fn hora(horas: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_796_133_600).unwrap() + time::Duration::hours(horas)
}

/// Una fecha de evento sin fin, con esos cupos, que empieza 10 días después de `hora(0)`.
pub fn fecha(cupos: Option<i32>) -> FechaEvento {
    FechaEvento::nueva(NuevaFecha {
        inicia_en: hora(240),
        termina_en: None,
        modalidad: Modalidad::Presencial,
        lugar: Some("Auditorio".into()),
        enlace: None,
        cupos: Cupos::desde_base(cupos).unwrap(),
    })
    .unwrap()
}

/// Los 3 recordatorios de una fecha, con la plantilla de prueba.
pub fn recordatorios(e: &Entorno, inicia_en: OffsetDateTime) -> Vec<RecordatorioAProgramar> {
    recordatorios_iniciales(inicia_en, hora(0))
        .unwrap()
        .into_iter()
        .map(|recordatorio| RecordatorioAProgramar {
            plantilla: Some(e.plantilla),
            recordatorio,
        })
        .collect()
}

/// Crea un evento de prueba con ese nombre, precio y cupos, con la persona como responsable.
pub async fn crear_evento(
    b: &Bases,
    e: &Entorno,
    nombre: &str,
    precio_centavos: i64,
    cupos: Option<i32>,
) -> EventoCreado {
    let f = fecha(cupos);
    let nuevo = NuevoEvento {
        producto: NuevoProducto {
            marca: e.marca,
            responsable: Some(e.persona),
            nombre: nombre.into(),
            precio_centavos,
            moneda: eventos_application::Moneda::Pen,
        },
        dirige: None,
        porcentaje_separacion: 50,
        enlace_grupo: None,
        recordatorios: recordatorios(e, f.inicia_en()),
        fecha: f,
    };
    escritura(b)
        .crear_evento(e.empresa, &autor(), &nuevo)
        .await
        .unwrap()
}

/// La inscripción pedida a un evento por un contacto, a la hora fija.
pub fn pedida(
    ev: &EventoCreado,
    contacto: ContactoId,
    acompanantes: i16,
    gratuita: bool,
) -> eventos_application::NuevaInscripcionPedida {
    eventos_application::NuevaInscripcionPedida {
        fecha: ev.fecha,
        producto: ev.producto,
        contacto,
        lead: None,
        prefijo: eventos_domain::PrefijoCodigo::nuevo("TAL").unwrap(),
        acompanantes: eventos_domain::Acompanantes::nuevo(acompanantes).unwrap(),
        limite_pago: None,
        gratuita,
        moneda: eventos_application::Moneda::Pen,
        ahora: hora(0),
        creado_por: None,
    }
}

/// Cuántas filas tiene una tabla para la empresa, contadas por el dueño (sin pasar por lo que prueba el adaptador).
pub async fn contar(b: &Bases, empresa: EmpresaId, tabla: &str) -> i64 {
    let mut tx = bd::transaccion_de(&b.dueno, empresa).await.unwrap();
    let sql = format!("SELECT COUNT(*) FROM {tabla} WHERE empresa_id = $1");
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(empresa.valor())
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// Un evento de 1 cupo ocupado por el contacto 0, que luego se cancela: queda 1 cupo libre y los demás esperan.
pub async fn con_un_cupo_libre(b: &Bases, e: &Entorno) -> eventos_application::EventoCreado {
    let ev = crear_evento(b, e, "Taller", 0, Some(1)).await;
    let w = escritura(b);
    let h = w
        .inscribir(e.empresa, &autor(), &pedida(&ev, e.contactos[0], 0, true))
        .await
        .unwrap();
    cancelar_inscripcion(&w, e.empresa, h.id).await;
    for (i, c) in e.contactos.iter().enumerate().skip(1) {
        w.anotar(e.empresa, &autor(), ev.fecha, *c, hora(i64::try_from(i).unwrap()))
            .await
            .unwrap();
    }
    ev
}

/// Cancela por el mismo puerto que guarda la inscripción y libera el cupo para la prueba de espera.
pub async fn cancelar_inscripcion(w: &Escritura, empresa: EmpresaId, id: eventos_api::InscripcionId) {
    let antes = CargarInscripcion::por_id(w, empresa, id)
        .await
        .unwrap()
        .unwrap()
        .inscripcion;
    let mut cancelada = antes.clone();
    cancelada.cancelar().unwrap();
    GuardarInscripcion::guardar_cambio(w, empresa, &autor(), id, &antes, &cancelada)
        .await
        .unwrap();
}
