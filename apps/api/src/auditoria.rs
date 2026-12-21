//! La auditoría de una empresa, de todos los módulos juntos (013-R10): `GET /v1/empresas/{e}/auditoria`. Cada módulo
//! guarda la suya en su propio esquema y la ofrece por [`ConsultaAuditoria`]; aquí se juntan por fecha SIN leer tablas
//! ajenas (ARCH-04). Es una consulta: no escribe nada.
//!
//! - [`Unidas`] junta dos fuentes en una (se anidan para más módulos).
//! - [`ServicioAuditoria`] decide el permiso (`auditoria:ver` con [`Actor::puede`]) y arma la página.
//! - [`rutas`] es el adaptador HTTP: lee la ruta y la consulta, llama al servicio y arma el JSON.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use empresas_api::{ConsultaEmpresas, EstadoEmpresaPublico};
use kernel::{
    Acceso, Actor, ConsultaAuditoria, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, Pagina, Permiso,
    RegistroAuditoria,
};
use plataforma::http::{ActorActual, ConsultaValida, ErrorHttp, RutaValida};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Reverse;
use std::sync::Arc;
use time::OffsetDateTime;
use uuid::Uuid;

/// Dos fuentes de auditoría que se leen como una sola: pide una y luego la otra (así un pedido toma una sola conexión del
/// pool a la vez, no dos) y se queda con las filas más nuevas de las dos juntas. Cada fuente trae hasta `limite + 1` de las suyas, así que las `limite + 1` más nuevas del conjunto salen
/// siempre de ahí.
pub struct Unidas<A, B>(pub A, pub B);

/// Las filas de las dos fuentes, de la más nueva a la más vieja (por `creado_en` y luego `id`), recortadas a `limite + 1`:
/// la de más indica que hay otra página.
fn juntar(
    mut a: Vec<RegistroAuditoria>,
    b: Vec<RegistroAuditoria>,
    limite: Limite,
) -> Vec<RegistroAuditoria> {
    a.extend(b);
    a.sort_by_key(|r| Reverse((r.creado_en, r.id)));
    a.truncate(usize::from(limite.valor()) + 1);
    a
}

impl<A: ConsultaAuditoria, B: ConsultaAuditoria> ConsultaAuditoria for Unidas<A, B> {
    /// Lee una fuente y después la otra, y las junta con [`juntar`]; si una falla, falla todo.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        let a = self.0.auditoria(empresa, despues, limite).await?;
        let b = self.1.auditoria(empresa, despues, limite).await?;
        Ok(juntar(a, b, limite))
    }
}

/// Por qué no se pudo leer la auditoría. El adaptador HTTP lo traduce a su código.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ErrorLeerAuditoria {
    #[error("la empresa no existe o no la ve")]
    NoExiste,
    #[error("el actor no tiene permiso")]
    SinPermiso,
    #[error(transparent)]
    Almacen(#[from] ErrorAlmacen),
}

/// Lo que pide quien lee: cuántas filas y desde dónde.
#[derive(Debug, Clone, Copy)]
pub struct FiltroAuditoria {
    pub despues: Option<CursorAuditoria>,
    pub limite: Limite,
}

/// El caso de uso de leer la auditoría: pregunta a la API de empresas por su estado (para la regla de acceso) y a las
/// fuentes por las filas. Genérico sobre las dos (DIP): en producción PostgreSQL por módulo; en pruebas, dobles.
pub struct ServicioAuditoria<E, C> {
    empresas: Arc<E>,
    fuentes: C,
}

impl<E: ConsultaEmpresas, C: ConsultaAuditoria> ServicioAuditoria<E, C> {
    /// Arma el servicio con la API de empresas (de la que sale el estado para la regla de acceso, como lo usa
    /// [`Self::listar`]) y las fuentes de auditoría ya juntas (normalmente una [`Unidas`]); lo llama [`crate::aplicacion`].
    pub fn nuevo(empresas: Arc<E>, fuentes: C) -> Self {
        Self { empresas, fuentes }
    }

    /// Una página de la auditoría de la empresa. Primero el permiso: la empresa tiene que existir y el actor poder
    /// `auditoria:ver` en ella ([`Actor::puede`], que da «sin permiso» a un miembro sin el permiso y «oculto» a quien no
    /// la ve o a quien la ve suspendida), y cada negación queda en las trazas con [`Acceso::registrar`]. Después lee con
    /// [`ConsultaAuditoria::auditoria`] y arma la [`Pagina`] con el cursor de la última fila devuelta.
    pub async fn listar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        f: FiltroAuditoria,
    ) -> Result<Pagina<RegistroAuditoria, CursorAuditoria>, ErrorLeerAuditoria> {
        let estado = self
            .empresas
            .estado(empresa)
            .await?
            .ok_or(ErrorLeerAuditoria::NoExiste)?;
        let activa = estado == EstadoEmpresaPublico::Activa;
        match actor
            .puede(empresa, Permiso::AuditoriaVer, activa)
            .registrar(actor, Some(empresa))
        {
            Acceso::Permitido => {}
            Acceso::SinPermiso => return Err(ErrorLeerAuditoria::SinPermiso),
            Acceso::Oculto => return Err(ErrorLeerAuditoria::NoExiste),
        }
        let filas = self.fuentes.auditoria(empresa, f.despues, f.limite).await?;
        Ok(Pagina::desde_filas(filas, f.limite, CursorAuditoria::de))
    }
}

/// Parámetros de `GET /v1/empresas/{e}/auditoria`: `limite` y el `despues` que devolvió la página anterior.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FiltroDto {
    limite: Option<u16>,
    despues: Option<String>,
}

/// Una fila de auditoría en la respuesta.
#[derive(Serialize)]
struct RegistroDto {
    id: Uuid,
    actor_tipo: &'static str,
    usuario_id: Option<Uuid>,
    accion: String,
    entidad: String,
    entidad_id: Option<Uuid>,
    cambios: Option<Value>,
    herramienta: Option<String>,
    resultado: &'static str,
    id_pedido: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    creado_en: OffsetDateTime,
}

impl From<RegistroAuditoria> for RegistroDto {
    /// Pasa la fila que devuelve [`ServicioAuditoria::listar`] a su forma HTTP (ARCH-03): los tipos de actor y resultado
    /// salen como su código de texto y las fechas, en RFC 3339; la usa [`listar`] para armar cada página.
    fn from(r: RegistroAuditoria) -> Self {
        Self {
            id: r.id,
            actor_tipo: r.actor_tipo.codigo(),
            usuario_id: r.usuario.map(|u| u.valor()),
            accion: r.accion,
            entidad: r.entidad,
            entidad_id: r.entidad_id,
            cambios: r.cambios,
            herramienta: r.herramienta,
            resultado: r.resultado.codigo(),
            id_pedido: r.id_pedido,
            creado_en: r.creado_en,
        }
    }
}

/// Una página de auditoría y el cursor de la siguiente (`null` si no hay más).
#[derive(Serialize)]
struct PaginaDto {
    datos: Vec<RegistroDto>,
    siguiente: Option<String>,
}

/// Traduce el error del caso de uso a su código HTTP y a un mensaje en español.
fn a_http(e: ErrorLeerAuditoria) -> ErrorHttp {
    match e {
        ErrorLeerAuditoria::NoExiste => ErrorHttp::no_existe("La empresa no existe."),
        ErrorLeerAuditoria::SinPermiso => ErrorHttp::sin_permiso(),
        ErrorLeerAuditoria::Almacen(a) => a.into(),
    }
}

/// `GET /v1/empresas/{e}/auditoria`: lee el pedido, llama a [`ServicioAuditoria::listar`] y arma la respuesta (ARCH-02).
/// Un `despues` que no sea un cursor que dio esta misma ruta es 400.
async fn listar<E: ConsultaEmpresas + 'static, C: ConsultaAuditoria + 'static>(
    State(servicio): State<Arc<ServicioAuditoria<E, C>>>,
    ActorActual(actor): ActorActual,
    RutaValida(empresa): RutaValida<Uuid>,
    ConsultaValida(f): ConsultaValida<FiltroDto>,
) -> Result<Json<PaginaDto>, ErrorHttp> {
    let despues = f
        .despues
        .as_deref()
        .map(str::parse::<CursorAuditoria>)
        .transpose()
        .map_err(|_| ErrorHttp::pedido_mal_formado("El cursor `despues` no es válido."))?;
    let filtro = FiltroAuditoria {
        despues,
        limite: Limite::desde(f.limite),
    };
    let pagina = servicio
        .listar(&actor, EmpresaId::desde(empresa), filtro)
        .await
        .map_err(a_http)?;
    Ok(Json(PaginaDto {
        datos: pagina.datos.into_iter().map(Into::into).collect(),
        siguiente: pagina.siguiente.map(|c| c.to_string()),
    }))
}

/// La ruta de la auditoría, con el servicio que le pasa [`crate::aplicacion`].
pub fn rutas<E: ConsultaEmpresas + 'static, C: ConsultaAuditoria + 'static>(
    servicio: Arc<ServicioAuditoria<E, C>>,
) -> Router {
    Router::new()
        .route("/v1/empresas/{id}/auditoria", get(listar::<E, C>))
        .with_state(servicio)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use kernel::{ActorTipo, Membresia, Resultado, UsuarioId};

    const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
    const OTRA: EmpresaId = EmpresaId::desde(Uuid::from_u128(2));

    /// Una fila `segundos` después de la época; el `id` desempata las del mismo instante.
    fn registro(segundos: i64, id: u128, entidad: &str) -> RegistroAuditoria {
        RegistroAuditoria {
            id: Uuid::from_u128(id),
            empresa: EMPRESA,
            actor_tipo: ActorTipo::Equipo,
            usuario: None,
            accion: "crear".into(),
            entidad: entidad.into(),
            entidad_id: None,
            cambios: None,
            herramienta: None,
            resultado: Resultado::Hecho,
            id_pedido: None,
            creado_en: OffsetDateTime::from_unix_timestamp(segundos).unwrap(),
        }
    }

    fn ids(filas: &[RegistroAuditoria]) -> Vec<u128> {
        filas.iter().map(|f| f.id.as_u128()).collect()
    }

    /// Una fuente en memoria con el mismo contrato que la de PostgreSQL: de la más nueva a la más vieja, después del
    /// cursor, hasta `limite + 1`.
    struct Fuente(Vec<RegistroAuditoria>);

    impl ConsultaAuditoria for Fuente {
        async fn auditoria(
            &self,
            empresa: EmpresaId,
            despues: Option<CursorAuditoria>,
            limite: Limite,
        ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
            let mut filas: Vec<_> = self
                .0
                .iter()
                .filter(|f| f.empresa == empresa)
                .filter(|f| despues.is_none_or(|c| CursorAuditoria::de(f) < c))
                .cloned()
                .collect();
            filas.sort_by_key(|f| Reverse(CursorAuditoria::de(f)));
            filas.truncate(usize::from(limite.valor()) + 1);
            Ok(filas)
        }
    }

    /// Una fuente que no responde.
    struct Caida;

    impl ConsultaAuditoria for Caida {
        async fn auditoria(
            &self,
            _: EmpresaId,
            _: Option<CursorAuditoria>,
            _: Limite,
        ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
            Err(ErrorAlmacen::NoDisponible)
        }
    }

    /// Una fuente que cuenta cuántas lecturas hay en vuelo a la vez (y cede el turno a mitad de la lectura, como una
    /// consulta a la base).
    struct Contada {
        en_vuelo: Arc<std::sync::atomic::AtomicUsize>,
        maximo: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl ConsultaAuditoria for Contada {
        async fn auditoria(
            &self,
            _: EmpresaId,
            _: Option<CursorAuditoria>,
            _: Limite,
        ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
            use std::sync::atomic::Ordering::SeqCst;
            let ahora = self.en_vuelo.fetch_add(1, SeqCst) + 1;
            self.maximo.fetch_max(ahora, SeqCst);
            tokio::task::yield_now().await;
            self.en_vuelo.fetch_sub(1, SeqCst);
            Ok(vec![])
        }
    }

    #[tokio::test]
    async fn las_fuentes_se_leen_una_despues_de_la_otra_para_tomar_una_sola_conexion() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let (en_vuelo, maximo) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let nueva = || Contada {
            en_vuelo: Arc::clone(&en_vuelo),
            maximo: Arc::clone(&maximo),
        };
        let unidas = Unidas(nueva(), nueva());
        unidas
            .auditoria(EMPRESA, None, Limite::desde(None))
            .await
            .unwrap();
        assert_eq!(maximo.load(SeqCst), 1, "nunca dos lecturas a la vez");
    }

    /// La API de empresas de mentira: devuelve el estado que se le diga.
    struct Empresas(Option<EstadoEmpresaPublico>);

    impl ConsultaEmpresas for Empresas {
        async fn estado(&self, _: EmpresaId) -> Result<Option<EstadoEmpresaPublico>, ErrorAlmacen> {
            Ok(self.0)
        }
        async fn ids(&self, _: Option<EmpresaId>, _: Limite) -> Result<Vec<EmpresaId>, ErrorAlmacen> {
            Ok(vec![])
        }
        async fn nombre(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(None)
        }
        async fn zona_horaria(&self, _: EmpresaId) -> Result<Option<String>, ErrorAlmacen> {
            Ok(Some("America/Lima".into()))
        }
    }

    fn servicio<C: ConsultaAuditoria>(
        estado: Option<EstadoEmpresaPublico>,
        fuentes: C,
    ) -> ServicioAuditoria<Empresas, C> {
        ServicioAuditoria::nuevo(Arc::new(Empresas(estado)), fuentes)
    }

    fn filtro() -> FiltroAuditoria {
        FiltroAuditoria {
            despues: None,
            limite: Limite::desde(None),
        }
    }

    fn miembro(empresa: EmpresaId, permisos: &[Permiso], activa: bool) -> Actor {
        Actor {
            usuario: Some(UsuarioId::desde(Uuid::from_u128(9))),
            admin_plataforma: false,
            membresias: vec![Membresia {
                empresa,
                rol: "Administrador".into(),
                permisos: permisos.to_vec(),
                marcas: None,
                activa,
            }],
        }
    }

    fn admin_plataforma() -> Actor {
        Actor {
            usuario: None,
            admin_plataforma: true,
            membresias: vec![],
        }
    }

    const ACTIVA: Option<EstadoEmpresaPublico> = Some(EstadoEmpresaPublico::Activa);

    #[test]
    fn juntar_ordena_de_la_mas_nueva_a_la_mas_vieja_desempata_por_id_y_recorta() {
        let a = vec![registro(10, 1, "empresa"), registro(30, 3, "empresa")];
        let b = vec![
            registro(20, 2, "membresia"),
            registro(30, 4, "membresia"),
            registro(5, 5, "membresia"),
        ];
        let todas = juntar(a.clone(), b.clone(), Limite::desde(Some(100)));
        assert_eq!(ids(&todas), [4, 3, 2, 1, 5], "mismo instante: gana el id mayor");
        // Con límite 2 se quedan 3 (2 + la de más que avisa que hay otra página): las 3 más nuevas del conjunto.
        assert_eq!(ids(&juntar(a, b, Limite::desde(Some(2)))), [4, 3, 2]);
    }

    #[tokio::test]
    async fn unidas_recorren_las_dos_fuentes_por_paginas_sin_repetir_ni_saltarse_filas() {
        let empresas = Fuente(vec![
            registro(10, 1, "empresa"),
            registro(40, 4, "empresa"),
            registro(60, 6, "empresa"),
        ]);
        let usuarios = Fuente(vec![
            registro(20, 2, "membresia"),
            registro(30, 3, "membresia"),
            registro(50, 5, "membresia"),
        ]);
        let unidas = Unidas(empresas, usuarios);
        let limite = Limite::desde(Some(2));
        let (mut vistas, mut despues, mut paginas) = (Vec::new(), None, 0);
        loop {
            let filas = unidas.auditoria(EMPRESA, despues, limite).await.unwrap();
            let pagina = Pagina::desde_filas(filas, limite, CursorAuditoria::de);
            vistas.extend(ids(&pagina.datos));
            paginas += 1;
            match pagina.siguiente {
                Some(c) => despues = Some(c),
                None => break,
            }
        }
        assert_eq!((vistas, paginas), (vec![6, 5, 4, 3, 2, 1], 3));
    }

    #[tokio::test]
    async fn si_una_fuente_falla_falla_todo_en_vez_de_mostrar_una_auditoria_incompleta() {
        let unidas = Unidas(Fuente(vec![registro(10, 1, "empresa")]), Caida);
        let r = unidas.auditoria(EMPRESA, None, Limite::desde(None)).await;
        assert_eq!(r, Err(ErrorAlmacen::NoDisponible));
    }

    #[tokio::test]
    async fn el_servicio_devuelve_la_pagina_con_el_cursor_de_la_ultima_fila() {
        let fuente = Fuente(vec![
            registro(10, 1, "empresa"),
            registro(20, 2, "empresa"),
            registro(30, 3, "empresa"),
        ]);
        let s = servicio(ACTIVA, fuente);
        let f = FiltroAuditoria {
            despues: None,
            limite: Limite::desde(Some(2)),
        };
        let p = s.listar(&admin_plataforma(), EMPRESA, f).await.unwrap();
        assert_eq!(ids(&p.datos), [3, 2]);
        assert_eq!(p.siguiente, Some(CursorAuditoria::de(&p.datos[1])));
    }

    #[tokio::test]
    async fn quien_tiene_auditoria_ver_la_ve_y_admin_plataforma_tambien() {
        let s = servicio(ACTIVA, Fuente(vec![registro(10, 1, "empresa")]));
        let con_permiso = miembro(EMPRESA, &[Permiso::AuditoriaVer], true);
        assert_eq!(
            s.listar(&con_permiso, EMPRESA, filtro())
                .await
                .unwrap()
                .datos
                .len(),
            1
        );
        assert_eq!(
            s.listar(&admin_plataforma(), EMPRESA, filtro())
                .await
                .unwrap()
                .datos
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn sin_el_permiso_es_403_aunque_el_rol_se_llame_administrador() {
        // La fuente caída prueba que ni se intenta leer: el error es el de permiso, no el de la fuente.
        let s = servicio(ACTIVA, Caida);
        let sin_permiso = miembro(EMPRESA, &[Permiso::PersonasManejar, Permiso::PersonasVer], true);
        assert_eq!(
            s.listar(&sin_permiso, EMPRESA, filtro()).await,
            Err(ErrorLeerAuditoria::SinPermiso)
        );
    }

    #[tokio::test]
    async fn lo_ajeno_lo_suspendido_y_lo_que_no_existe_es_404_y_no_se_lee() {
        let permisos = [Permiso::AuditoriaVer];
        let s = servicio(ACTIVA, Caida);
        // Con el permiso, pero en otra empresa; con la membresía suspendida; sin ninguna membresía.
        assert_eq!(
            s.listar(&miembro(OTRA, &permisos, true), EMPRESA, filtro()).await,
            Err(ErrorLeerAuditoria::NoExiste)
        );
        assert_eq!(
            s.listar(&miembro(EMPRESA, &permisos, false), EMPRESA, filtro())
                .await,
            Err(ErrorLeerAuditoria::NoExiste)
        );
        let nadie = Actor {
            usuario: None,
            admin_plataforma: false,
            membresias: vec![],
        };
        assert_eq!(
            s.listar(&nadie, EMPRESA, filtro()).await,
            Err(ErrorLeerAuditoria::NoExiste)
        );
        // La empresa suspendida se le oculta a su gente, pero no a admin-plataforma.
        let suspendida = servicio(
            Some(EstadoEmpresaPublico::Suspendida),
            Fuente(vec![registro(10, 1, "empresa")]),
        );
        assert_eq!(
            suspendida
                .listar(&miembro(EMPRESA, &permisos, true), EMPRESA, filtro())
                .await,
            Err(ErrorLeerAuditoria::NoExiste)
        );
        assert!(
            suspendida
                .listar(&admin_plataforma(), EMPRESA, filtro())
                .await
                .is_ok()
        );
        // Una empresa que no existe es 404 hasta para admin-plataforma.
        let inexistente = servicio(None, Fuente(vec![]));
        assert_eq!(
            inexistente.listar(&admin_plataforma(), EMPRESA, filtro()).await,
            Err(ErrorLeerAuditoria::NoExiste)
        );
    }

    #[tokio::test]
    async fn solo_se_lee_la_empresa_pedida() {
        let mut de_otra = registro(50, 9, "empresa");
        de_otra.empresa = OTRA;
        let s = servicio(ACTIVA, Fuente(vec![registro(10, 1, "empresa"), de_otra]));
        let p = s.listar(&admin_plataforma(), EMPRESA, filtro()).await.unwrap();
        assert_eq!(ids(&p.datos), [1]);
    }
}
