//! Lo que comparten las pruebas de integración de ventas: la base de prueba migrada, una empresa con sus datos de apoyo (marca,
//! personas, contacto, oportunidad y archivo) y el servicio armado con los adaptadores reales.
#![allow(dead_code, clippy::unwrap_used, clippy::panic)]

use kernel::{Actor, ContactoId, EmpresaId, ErrorAlmacen, MarcaId, Membresia, Permiso, UsuarioId};
use plataforma::bd;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;
use ventas_application::ports::outbound::{
    ConsultaEmpresa, EstadoEmpresa, LeerMarcasVisibles, SeparacionDelPedido, SinAlmacenDeCapturas,
};
use ventas_application::{ServicioComandosVentas, ServicioConsultasVentas};
use ventas_outbound::{AlCambiarPedido, EscrituraVentasPg, LecturaVentasPg, RelojDelSistema, SinEnganche};

pub struct Bases {
    pub app: PgPool,
    pub dueno: PgPool,
}

/// Migra, como dueño, lo que ventas necesita en el orden de `migrar` (apps/api): empresas, usuarios, contactos, archivos,
/// publicaciones y conversaciones (a las que apunta seguimiento 0007), seguimiento y ventas. Con `ventas_hasta`, ventas solo llega
/// hasta esa migración ([`migrar_ventas_hasta`]): la base «de antes» de una migración que se prueba sobre datos.
pub async fn migrar_todo(dueno: &PgPool, ventas_hasta: Option<i64>) {
    let modulos = [
        (empresas_outbound::migraciones(), empresas_outbound::ESQUEMA),
        (usuarios_outbound::migraciones(), usuarios_outbound::ESQUEMA),
        (contactos_outbound::migraciones(), contactos_outbound::ESQUEMA),
        (archivos_outbound::migraciones(), archivos_outbound::ESQUEMA),
    ];
    for (migraciones, esquema) in modulos {
        bd::migrar(dueno, migraciones, esquema).await.unwrap();
    }
    bd::migrar(
        dueno,
        conversaciones_outbound::migraciones(),
        conversaciones_outbound::ESQUEMA,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        dueno,
        publicaciones_outbound::migraciones(),
        publicaciones_outbound::ESQUEMA,
        publicaciones_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    bd::migrar_hasta(
        dueno,
        seguimiento_outbound::migraciones(),
        seguimiento_outbound::ESQUEMA,
        seguimiento_outbound::ANTES_DE_CAMPANAS,
    )
    .await
    .unwrap();
    match ventas_hasta {
        None => bd::migrar(dueno, ventas_outbound::migraciones(), ventas_outbound::ESQUEMA)
            .await
            .unwrap(),
        Some(n) => migrar_ventas_hasta(dueno, n).await.unwrap(),
    }
}

/// Migra ventas solo hasta la migración `n`, con su propio registro (`ventas._sqlx_migrations`) como `bd::migrar`. La usan
/// [`migrar_todo`] y las pruebas que aplican una sola migración sobre datos.
pub async fn migrar_ventas_hasta(dueno: &PgPool, n: i64) -> Result<(), sqlx::Error> {
    let mut m = ventas_outbound::migraciones();
    m.create_schema(ventas_outbound::ESQUEMA);
    m.dangerous_set_table_name(format!("{}._sqlx_migrations", ventas_outbound::ESQUEMA));
    m.run_to(n, dueno).await?;
    Ok(())
}

/// Las dos bases (crm_app y el dueño) con todas las migraciones ya corridas ([`migrar_todo`]); `None` si no hay base y no se exige.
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
    migrar_todo(&dueno, None).await;
    Some(Bases {
        app: bd::conectar(&url, 10).await.unwrap(),
        dueno,
    })
}

/// Una empresa con lo que las tablas de ventas necesitan.
pub struct Entorno {
    pub empresa: EmpresaId,
    pub marca: MarcaId,
    pub contacto: ContactoId,
    pub oportunidad: Uuid,
    pub archivo: Uuid,
    /// Tres personas con membresía: 0 pide, 1 aprueba, 2 revisa.
    pub personas: [UsuarioId; 3],
}

/// Una transacción del dueño con la empresa fijada, para sembrar datos que `crm_app` no crea por su cuenta.
async fn sembrar(dueno: &PgPool, empresa: EmpresaId) -> sqlx::Transaction<'static, sqlx::Postgres> {
    bd::transaccion_de(dueno, empresa).await.unwrap()
}

/// Crea una empresa nueva y todo lo que necesita (el slug y los correos no chocan con otras pruebas en paralelo).
pub async fn entorno(b: &Bases) -> Entorno {
    let sufijo = Uuid::new_v4().simple().to_string();
    let empresa_id: Uuid =
        sqlx::query_scalar("INSERT INTO empresas.empresas (nombre, slug) VALUES ('Prueba', $1) RETURNING id")
            .bind(format!("ventas-{}", &sufijo[..12]))
            .fetch_one(&b.app)
            .await
            .unwrap();
    let empresa = EmpresaId::desde(empresa_id);
    let mut tx = sembrar(&b.dueno, empresa).await;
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
    let mut personas = vec![];
    for n in 0..3 {
        let usuario: Uuid =
            sqlx::query_scalar("INSERT INTO usuarios.usuarios (email, nombre) VALUES ($1, $2) RETURNING id")
                .bind(format!("v{n}-{}@prueba.example", &sufijo[..12]))
                .bind(format!("Persona {n}"))
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        sqlx::query("INSERT INTO usuarios.membresias (empresa_id, usuario_id, rol_id, nombre) VALUES ($1, $2, $3, $4)")
            .bind(empresa_id)
            .bind(usuario)
            .bind(rol)
            .bind(format!("Persona {n}"))
            .execute(&mut *tx)
            .await
            .unwrap();
        personas.push(UsuarioId::desde(usuario));
    }
    let contacto: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Ana Prueba') RETURNING id",
    )
    .bind(empresa_id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let oportunidad: Uuid = sqlx::query_scalar(
        "INSERT INTO seguimiento.oportunidades (empresa_id, contacto_id, marca_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(empresa_id)
    .bind(contacto)
    .bind(marca)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let archivo: Uuid = sqlx::query_scalar(
        "INSERT INTO archivos.archivos (empresa_id, ruta, tipo_mime, bytes, huella) VALUES ($1, $2, 'image/png', 10, $3) RETURNING id",
    )
    .bind(empresa_id)
    .bind(format!("{empresa_id}/captura"))
    .bind(format!("{:0>64}", sufijo))
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Entorno {
        empresa,
        marca: MarcaId::desde(marca),
        contacto: ContactoId::desde(contacto),
        oportunidad,
        archivo,
        personas: [personas[0], personas[1], personas[2]],
    }
}

/// Otro contacto de la misma empresa (para probar una oportunidad que no es suya).
pub async fn otro_contacto(b: &Bases, e: &Entorno) -> ContactoId {
    let mut tx = sembrar(&b.dueno, e.empresa).await;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO contactos.contactos (empresa_id, nombre) VALUES ($1, 'Otra Persona') RETURNING id",
    )
    .bind(e.empresa.valor())
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    ContactoId::desde(id)
}

/// Una persona del equipo con los permisos dados.
pub fn actor(e: &Entorno, persona: usize, permisos: &[Permiso]) -> Actor {
    Actor {
        usuario: Some(e.personas[persona]),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: e.empresa,
            rol: "Prueba".into(),
            permisos: permisos.to_vec(),
            marcas: None,
            activa: true,
        }],
    }
}

/// Todos los permisos de ventas.
pub const TODOS: [Permiso; 5] = [
    Permiso::ProductosManejar,
    Permiso::InscripcionesManejar,
    Permiso::PagosValidar,
    Permiso::ReembolsosRegistrar,
    Permiso::ReembolsosAprobar,
];

pub struct EmpresaActiva;

impl ConsultaEmpresa for EmpresaActiva {
    /// Toda empresa existe y está activa.
    async fn estado(&self, _: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(Some(EstadoEmpresa::Activa))
    }
}

pub struct SeparacionFija(pub Option<u8>);

impl SeparacionDelPedido for SeparacionFija {
    /// El porcentaje fijo de la prueba.
    async fn porcentaje(
        &self,
        _: EmpresaId,
        _: &[ventas_api::ItemPedidoId],
    ) -> Result<Option<u8>, ErrorAlmacen> {
        Ok(self.0)
    }
}

pub struct MarcasTodas;

impl LeerMarcasVisibles for MarcasTodas {
    /// Todas las marcas, para cualquier persona.
    async fn marcas_visibles(
        &self,
        _: EmpresaId,
        _: UsuarioId,
    ) -> Result<kernel::MarcasVisibles, ErrorAlmacen> {
        Ok(kernel::MarcasVisibles::Todas)
    }
}

pub type Servicio<H = SinEnganche> = ServicioComandosVentas<
    EscrituraVentasPg<H>,
    EmpresaActiva,
    RelojDelSistema,
    SeparacionFija,
    MarcasTodas,
    SinAlmacenDeCapturas,
>;

/// El servicio de comandos con la escritura real y la separación dada (50 % en las pruebas de eventos).
pub fn servicio(b: &Bases, separacion: Option<u8>) -> Servicio {
    ServicioComandosVentas::nuevo(
        EscrituraVentasPg::nuevo(b.app.clone()),
        EmpresaActiva,
        RelojDelSistema,
        SeparacionFija(separacion),
        MarcasTodas,
        SinAlmacenDeCapturas,
    )
}

/// El servicio con un enganche propio (para probar que un fallo deshace todo).
pub fn servicio_con<H: AlCambiarPedido>(b: &Bases, enganche: H, separacion: Option<u8>) -> Servicio<H> {
    ServicioComandosVentas::nuevo(
        EscrituraVentasPg::con_enganche(b.app.clone(), enganche),
        EmpresaActiva,
        RelojDelSistema,
        SeparacionFija(separacion),
        MarcasTodas,
        SinAlmacenDeCapturas,
    )
}

/// Las consultas con la lectura real.
pub fn consultas(b: &Bases) -> ServicioConsultasVentas<LecturaVentasPg> {
    ServicioConsultasVentas::nuevo(LecturaVentasPg::nuevo(b.app.clone()))
}

/// Cuenta filas de una consulta `SELECT count(*)` dentro de la empresa fijada.
pub async fn contar(b: &Bases, empresa: EmpresaId, sql: &str) -> i64 {
    let mut tx = bd::transaccion_de(&b.app, empresa).await.unwrap();
    sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

/// Lee un texto de una consulta de una sola fila, dentro de la empresa.
pub async fn contar_texto(b: &Bases, e: &Entorno, sql: &str) -> String {
    let mut tx = bd::transaccion_de(&b.app, e.empresa).await.unwrap();
    sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}
