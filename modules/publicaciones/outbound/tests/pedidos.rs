//! El adaptador de lectura de pedidos con un doble de la consulta de IA: cada estado se traduce con lo que le toca (hora de
//! vuelta solo esperando cupo, publicación solo terminado, motivo solo fallido) y un trabajo que no es de publicaciones no se
//! ve. Sin base ni red.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ia_api::{ConsultaTrabajosIa, EstadoDeTrabajo, MotivoFallo as MotivoIa, Tarea, TrabajoId, VistaTrabajo};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId};
use publicaciones_application::ports::outbound::{EstadoDePedido, LeerPedidos, MotivoFallo};
use publicaciones_application::use_cases::{EntradaTrabajo, VERSION_ENTRADA};
use publicaciones_outbound::PedidosDeIa;
use std::sync::{Arc, Mutex};
use time::OffsetDateTime;
use uuid::Uuid;

const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
const TRABAJO: Uuid = Uuid::from_u128(0xD1);
const PUBLICACION: Uuid = Uuid::from_u128(0x1001);
const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0xA1));

/// La entrada que escribe publicaciones al encolar, de esa marca.
fn entrada_de(marca: MarcaId) -> String {
    serde_json::to_string(&EntradaTrabajo {
        version: VERSION_ENTRADA,
        publicacion: PUBLICACION,
        solicitado_por: Uuid::from_u128(0xC1),
        marca: marca.valor(),
        formato: "imagen".into(),
        plataforma: "instagram".into(),
        tema: "Cómo fijar tu precio".into(),
        brief: None,
        laminas: None,
        evento: None,
        id_pedido: "p-1".into(),
    })
    .unwrap()
}

/// La consulta de IA con un solo trabajo cargado y lo que le preguntaron.
#[derive(Clone, Default)]
struct ConsultaFalsa {
    vista: Arc<Mutex<Option<VistaTrabajo>>>,
    preguntas: Arc<Mutex<Vec<(EmpresaId, TrabajoId)>>>,
    falla: Arc<Mutex<bool>>,
}

impl ConsultaTrabajosIa for ConsultaFalsa {
    async fn ver(
        &self,
        empresa: EmpresaId,
        trabajo: TrabajoId,
    ) -> Result<Option<VistaTrabajo>, ErrorAlmacen> {
        self.preguntas.lock().unwrap().push((empresa, trabajo));
        if *self.falla.lock().unwrap() {
            return Err(ErrorAlmacen::NoDisponible);
        }
        Ok(self.vista.lock().unwrap().clone())
    }
}

fn vista(estado: EstadoDeTrabajo) -> VistaTrabajo {
    VistaTrabajo {
        id: TrabajoId::desde(TRABAJO),
        tarea: Tarea::Texto,
        // El trabajo ya conectado con su publicación (lo hace la entrega); en los estados sin entregar no se debe mostrar.
        publicacion: Some(PUBLICACION),
        entrada: entrada_de(MARCA),
        estado,
        // Los datos que NO le tocan al estado también vienen cargados: el adaptador no los deja salir.
        vuelve_en: Some(OffsetDateTime::UNIX_EPOCH + time::Duration::hours(5)),
        motivo: Some(MotivoIa::LimitePlan),
        creado_en: OffsetDateTime::UNIX_EPOCH,
    }
}

async fn pedido(v: VistaTrabajo) -> Option<publicaciones_application::ports::outbound::PedidoVista> {
    let c = ConsultaFalsa::default();
    *c.vista.lock().unwrap() = Some(v);
    PedidosDeIa::nuevo(c).pedido(EMPRESA, TRABAJO).await.unwrap()
}

#[tokio::test]
async fn cada_estado_trae_solo_lo_que_le_toca() {
    let hora = Some(OffsetDateTime::UNIX_EPOCH + time::Duration::hours(5));
    for (estado, esperado, vuelve, publicacion, motivo) in [
        (EstadoDeTrabajo::EnCola, EstadoDePedido::EnCola, None, None, None),
        (
            EstadoDeTrabajo::EnCurso,
            EstadoDePedido::EnCurso,
            None,
            None,
            None,
        ),
        (
            EstadoDeTrabajo::EsperaCupo,
            EstadoDePedido::EsperaCupo,
            hora,
            None,
            None,
        ),
        (
            EstadoDeTrabajo::Terminado,
            EstadoDePedido::Terminado,
            None,
            Some(PUBLICACION),
            None,
        ),
        (
            EstadoDeTrabajo::Fallido,
            EstadoDePedido::Fallido,
            None,
            None,
            Some(MotivoFallo::LimitePlan),
        ),
        (
            EstadoDeTrabajo::Cancelado,
            EstadoDePedido::Cancelado,
            None,
            None,
            None,
        ),
    ] {
        let p = pedido(vista(estado)).await.unwrap();
        assert_eq!(
            (p.trabajo, p.estado, p.vuelve_en, p.publicacion, p.motivo),
            (TRABAJO, esperado, vuelve, publicacion, motivo),
            "{estado:?}"
        );
    }
}

#[tokio::test]
async fn todos_los_motivos_de_la_cola_se_traducen() {
    for (de_ia, esperado) in [
        (MotivoIa::SinSesion, MotivoFallo::SinSesion),
        (MotivoIa::SesionVencida, MotivoFallo::SesionVencida),
        (MotivoIa::LimitePlan, MotivoFallo::LimitePlan),
        (MotivoIa::ModeloNoDisponible, MotivoFallo::ModeloNoDisponible),
        (MotivoIa::Tiempo, MotivoFallo::Tiempo),
        (MotivoIa::Otro, MotivoFallo::Otro),
    ] {
        let mut v = vista(EstadoDeTrabajo::Fallido);
        v.motivo = Some(de_ia);
        assert_eq!(pedido(v).await.unwrap().motivo, Some(esperado));
    }
}

#[tokio::test]
async fn un_trabajo_que_no_es_de_texto_no_es_un_pedido_de_publicacion() {
    for tarea in [Tarea::Imagen, Tarea::Analisis] {
        let mut v = vista(EstadoDeTrabajo::Terminado);
        v.tarea = tarea;
        assert!(pedido(v).await.is_none(), "{tarea:?}");
    }
}

#[tokio::test]
async fn pregunta_con_la_empresa_y_el_trabajo_y_pasa_lo_que_no_existe_y_los_fallos() {
    let c = ConsultaFalsa::default();
    let lectura = PedidosDeIa::nuevo(c.clone());
    assert!(lectura.pedido(EMPRESA, TRABAJO).await.unwrap().is_none());
    assert_eq!(
        c.preguntas.lock().unwrap().as_slice(),
        [(EMPRESA, TrabajoId::desde(TRABAJO))]
    );
    *c.falla.lock().unwrap() = true;
    assert_eq!(
        lectura.pedido(EMPRESA, TRABAJO).await.unwrap_err(),
        ErrorAlmacen::NoDisponible
    );
}

// Aceptación: 019-R2
#[tokio::test]
async fn la_marca_del_pedido_sale_de_la_entrada_del_trabajo() {
    let otra = MarcaId::desde(Uuid::from_u128(0xB2));
    for marca in [MARCA, otra] {
        let mut v = vista(EstadoDeTrabajo::EnCola);
        v.entrada = entrada_de(marca);
        assert_eq!(pedido(v).await.unwrap().marca, marca);
    }
}

// Seguridad: una entrada que no es de publicaciones (un trabajo de otro módulo con tarea de texto) no es un pedido: no existe, y no
// se escribe ni su contenido en el error.
#[tokio::test]
async fn una_entrada_ajena_no_es_un_pedido_y_se_trata_como_inexistente() {
    for entrada in [
        r#"{"secreto": "dato-de-una-persona"}"#,
        r#"{"marca": "no-es-un-id", "tema": "x"}"#,
        "no es json",
        "{}",
    ] {
        let mut v = vista(EstadoDeTrabajo::EnCola);
        v.entrada = entrada.into();
        assert!(pedido(v).await.is_none(), "{entrada}");
    }
}
