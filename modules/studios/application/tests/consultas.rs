//! Pruebas de las consultas de Studios con dobles de lectura: permiso `studios:ver`, marcas visibles (041-R2) y descarga del
//! video (solo con permiso y de una marca visible). Las consultas nunca tocan puertos de escritura.

#![allow(clippy::unwrap_used)]

mod doble;

use doble::*;
use kernel::{EmpresaId, ErrorAlmacen, Limite, MarcaId, MarcasVisibles, Permiso};
use studios_application::ports::inbound::*;
use studios_application::ports::outbound::*;
use studios_application::use_cases::ServicioConsultas;
use uuid::Uuid;

/// Lectura en memoria: dos producciones, una de cada marca, la de `MARCA` ya con video.
#[derive(Clone, Default)]
struct Lectura;

/// Una vista de producción de esa marca.
fn vista(id: u128, marca: Uuid, con_video: bool) -> ProduccionVista {
    ProduccionVista {
        id: Uuid::from_u128(id),
        marca: MarcaId::desde(marca),
        solicitante: PERSONA,
        modo: "reels".into(),
        formato: "vertical".into(),
        orden: "orden".into(),
        duracion_ms: 30_000,
        estado: "revision".into(),
        etapa: "revision".into(),
        correcciones: 0,
        nota: None,
        motivo_fallo: None,
        skill_clave: None,
        skill_version: None,
        tiene_video: con_video,
        materiales: vec![],
        version: 1,
        creado_en: hora(),
    }
}

impl LeerProducciones for Lectura {
    async fn ver(
        &self,
        e: EmpresaId,
        id: Uuid,
        m: &MarcasVisibles,
    ) -> Result<Option<ProduccionVista>, ErrorAlmacen> {
        let todas = [vista(1, MARCA, true), vista(2, OTRA_MARCA, true)];
        Ok(todas
            .into_iter()
            .find(|v| e == empresa() && v.id == id && m.permite(v.marca)))
    }

    async fn listar(
        &self,
        e: EmpresaId,
        m: &MarcasVisibles,
        estado: Option<&str>,
        _: Option<CursorProducciones>,
        _: Limite,
    ) -> Result<Vec<ResumenProduccion>, ErrorAlmacen> {
        let todas = [vista(1, MARCA, true), vista(2, OTRA_MARCA, true)];
        Ok(todas
            .into_iter()
            .filter(|v| e == empresa() && m.permite(v.marca) && estado.is_none_or(|s| s == v.estado))
            .map(|v| ResumenProduccion {
                id: v.id,
                marca: v.marca,
                modo: v.modo,
                formato: v.formato,
                orden: v.orden,
                duracion_ms: v.duracion_ms,
                estado: v.estado,
                etapa: v.etapa,
                motivo_fallo: v.motivo_fallo,
                tiene_video: v.tiene_video,
                version: v.version,
                creado_en: v.creado_en,
            })
            .collect())
    }

    async fn ruta_video(
        &self,
        e: EmpresaId,
        id: Uuid,
        m: &MarcasVisibles,
    ) -> Result<Option<String>, ErrorAlmacen> {
        // La producción 3 tiene un video que pesa más de lo que se sirve (el doble de carpetas lo reconoce por su nombre).
        if id == Uuid::from_u128(3) {
            return Ok(Some("grande/1.mp4".into()));
        }
        Ok(self.ver(e, id, m).await?.map(|v| format!("{e}/{}/1.mp4", v.id)))
    }
}

impl LeerMateriales for Lectura {
    async fn listar(
        &self,
        _: EmpresaId,
        _: &MarcasVisibles,
        _: Option<CursorMateriales>,
        _: Limite,
    ) -> Result<Vec<MaterialVista>, ErrorAlmacen> {
        Ok(vec![])
    }
}

impl LeerPerfiles for Lectura {
    async fn perfil(
        &self,
        _: EmpresaId,
        marca: MarcaId,
        m: &MarcasVisibles,
    ) -> Result<Option<PerfilVista>, ErrorAlmacen> {
        Ok(m.permite(marca).then(|| PerfilVista {
            marca,
            publico: String::new(),
            voz: "Cercana".into(),
            paleta: String::new(),
            tipografia: String::new(),
            ofertas: String::new(),
            referencias: String::new(),
            version: 0,
        }))
    }
}

type Servicio = ServicioConsultas<Mundo, Mundo, Mundo, Lectura, Lectura, Lectura, Mundo>;

/// Las consultas sobre un mundo que decide las marcas visibles.
fn servicio(m: &Mundo) -> Servicio {
    ServicioConsultas::nuevo(
        m.clone(),
        m.clone(),
        m.clone(),
        Lectura,
        Lectura,
        Lectura,
        m.clone(),
    )
}

const VER: [Permiso; 1] = [Permiso::StudiosVer];

#[tokio::test]
async fn solo_se_ven_las_producciones_de_las_marcas_que_la_persona_ve() {
    // Aceptación: 041-R2
    let m = Mundo::default();
    m.0.lock().unwrap().marcas_visibles = Some(vec![MARCA]);
    let s = servicio(&m);
    let propia = Uuid::from_u128(1);
    let ajena = Uuid::from_u128(2);
    assert!(s.ver(&actor(&VER), empresa(), propia).await.is_ok());
    assert_eq!(
        s.ver(&actor(&VER), empresa(), ajena).await,
        Err(ErrorStudios::NoExiste),
        "404, no 403"
    );
    let pagina = s
        .listar(
            &actor(&VER),
            empresa(),
            FiltroProducciones {
                estado: None,
                despues: None,
                limite: Limite::desde(None),
            },
        )
        .await
        .unwrap();
    assert_eq!(pagina.datos.len(), 1);
    assert_eq!(
        s.perfil(&actor(&VER), empresa(), MarcaId::desde(OTRA_MARCA))
            .await,
        Err(ErrorStudios::NoExiste)
    );
}

#[tokio::test]
async fn sin_el_permiso_de_ver_no_se_lee_nada_ni_se_descarga() {
    // Aceptación: 041-R2
    // Seguridad: la descarga exige permiso y marca visible
    let m = Mundo::default();
    let s = servicio(&m);
    let sin = actor(&[Permiso::StudiosPedir]);
    assert_eq!(
        s.ver(&sin, empresa(), Uuid::from_u128(1)).await,
        Err(ErrorStudios::SinPermiso)
    );
    assert_eq!(
        s.video(&sin, empresa(), Uuid::from_u128(1)).await,
        Err(ErrorStudios::SinPermiso)
    );
    m.0.lock().unwrap().marcas_visibles = Some(vec![OTRA_MARCA]);
    assert_eq!(
        s.video(&actor(&VER), empresa(), Uuid::from_u128(1)).await,
        Err(ErrorStudios::NoExiste)
    );
    let v = s
        .video(&actor(&VER), empresa(), Uuid::from_u128(2))
        .await
        .unwrap();
    assert_eq!(v.nombre, format!("produccion-{}.mp4", Uuid::from_u128(2)));
    let otra = EmpresaId::desde(Uuid::from_u128(0xFF));
    assert_eq!(
        s.ver(&actor(&VER), otra, Uuid::from_u128(1)).await,
        Err(ErrorStudios::Oculto)
    );
}

#[tokio::test]
async fn un_estado_desconocido_en_el_filtro_es_un_dato_invalido() {
    let m = Mundo::default();
    let r = servicio(&m)
        .listar(
            &actor(&VER),
            empresa(),
            FiltroProducciones {
                estado: Some("raro"),
                despues: None,
                limite: Limite::desde(None),
            },
        )
        .await;
    assert!(matches!(r, Err(ErrorStudios::Invalido { campo: "estado", .. })));
}

#[tokio::test]
async fn el_perfil_de_una_marca_que_no_existe_es_404_aunque_la_persona_vea_todas() {
    // Aceptación: 041-R12
    // Seguridad: con «todas las marcas» el filtro deja pasar cualquier id; la marca inexistente o ajena no devuelve un perfil vacío
    let m = Mundo::default();
    let s = servicio(&m);
    let inexistente = MarcaId::desde(Uuid::from_u128(0xDEAD));
    assert_eq!(
        s.perfil(&actor(&VER), empresa(), inexistente).await,
        Err(ErrorStudios::NoExiste)
    );
    assert!(
        s.perfil(&actor(&VER), empresa(), MarcaId::desde(MARCA))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn un_video_que_pesa_mas_de_lo_que_se_sirve_dice_su_limite_y_no_es_un_404() {
    // Aceptación: 041-R8
    let m = Mundo::default();
    let r = servicio(&m)
        .video(&actor(&VER), empresa(), Uuid::from_u128(3))
        .await;
    assert!(
        matches!(r, Err(ErrorStudios::NoDisponible(motivo)) if motivo.contains("256 MiB")),
        "{r:?}"
    );
}
