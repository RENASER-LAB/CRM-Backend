//! `EncolarPlantilla` con dobles en memoria (spec 026): elegir el número de la marca, exigir la plantilla aprobada, buscar o crear el
//! contacto y dejar el mensaje del sistema en la cola, con auditoría. Cada regla tiene su camino que falla. La prueba contra
//! PostgreSQL está en `apps/api/tests/encolar_plantilla.rs`.
#![allow(clippy::unwrap_used)]

mod comun;

use comun::{EMPRESA, LINEA, LINEA_B, Mundo, OTRA_EMPRESA};
use conversaciones_api::{EncolarPlantilla, ErrorEncolarPlantilla, EstadoCanal, Plataforma};
use conversaciones_application::ports::outbound::EstadoEmpresa;
use conversaciones_application::{CanalVista, ServicioComandosBot};
use kernel::{CanalId, EmpresaId, ErrorAlmacen, MarcaId, PlantillaId, Version};
use uuid::Uuid;

const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0xA1));
const OTRA_MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0xA2));
const PLANTILLA_A: PlantillaId = PlantillaId::desde(Uuid::from_u128(0x61));
const PLANTILLA_B: PlantillaId = PlantillaId::desde(Uuid::from_u128(0x62));

type Servicio = ServicioComandosBot<Mundo, Mundo, Mundo, Mundo>;

fn whatsapp(id: CanalId, marca: Option<MarcaId>, estado: EstadoCanal) -> CanalVista {
    CanalVista {
        id,
        marca_id: marca,
        plataforma: Plataforma::Whatsapp,
        nombre: "Número".into(),
        id_externo: format!("ext-{id}"),
        estado,
        requiere_autorizacion: false,
        integracion_id: None,
        cuenta_anuncios_id: None,
        version: Version(1),
    }
}

/// Dos números de la marca (el segundo es el de respaldo), uno de otra marca y la plantilla «recordatorio» aprobada solo en el primero.
fn mundo() -> (Mundo, Servicio) {
    let m = Mundo::nuevo();
    m.con(|d| {
        d.canales
            .push((EMPRESA, whatsapp(LINEA, Some(MARCA), EstadoCanal::Conectado)));
        d.canales
            .push((EMPRESA, whatsapp(LINEA_B, Some(MARCA), EstadoCanal::Conectado)));
        d.catalogo
            .push((EMPRESA, LINEA, "recordatorio".into(), true, PLANTILLA_A));
        d.catalogo
            .push((EMPRESA, LINEA, "pendiente".into(), false, PLANTILLA_B));
        d.catalogo
            .push((EMPRESA, LINEA_B, "solo_b".into(), true, PLANTILLA_B));
    });
    let s = ServicioComandosBot::nuevo(m.clone(), m.clone(), m.clone(), m.clone());
    (m, s)
}

async fn encolar(
    s: &Servicio,
    marca: MarcaId,
    telefono: &str,
    plantilla: &str,
) -> Result<kernel::MensajeId, ErrorEncolarPlantilla> {
    s.encolar(
        EMPRESA,
        marca,
        telefono,
        plantilla,
        vec!["Ana".into(), "20 de diciembre".into()],
        None,
    )
    .await
}

#[tokio::test]
async fn encola_la_plantilla_en_el_primer_numero_de_la_marca_como_sistema() {
    // Aceptación: 026-A18
    let (m, s) = mundo();
    let id = encolar(&s, MARCA, "+51987654321", "recordatorio").await.unwrap();
    let guardado = m.con(|d| d.encolados.clone());
    assert_eq!(guardado.len(), 1);
    let (mensaje, canal, _, plantilla, variables) = &guardado[0];
    assert_eq!((*mensaje, *canal, *plantilla), (id, LINEA, PLANTILLA_A));
    assert_eq!(variables, &vec!["Ana".to_owned(), "20 de diciembre".to_owned()]);
    assert_eq!(m.auditoria(), vec![("sistema", "encolar_plantilla")]);
    assert_eq!(m.con(|d| d.llamadas_a_contactos), 1);
    // Otra vez: otro mensaje (no es idempotente) pero el mismo contacto.
    let otro = encolar(&s, MARCA, "+51987654321", "recordatorio").await.unwrap();
    assert_ne!(otro, id);
    assert_eq!(m.con(|d| d.contactos.len()), 1);
}

#[tokio::test]
async fn sin_numero_o_sin_plantilla_aprobada_no_se_encola_ni_se_crea_el_contacto() {
    // Aceptación: 026-A19
    let (m, s) = mundo();
    for (marca, plantilla, esperado) in [
        (OTRA_MARCA, "recordatorio", ErrorEncolarPlantilla::SinNumero),
        (MARCA, "pendiente", ErrorEncolarPlantilla::PlantillaNoDisponible),
        (MARCA, "no_existe", ErrorEncolarPlantilla::PlantillaNoDisponible),
        // Aprobada en el segundo número, pero se elige el primero.
        (MARCA, "solo_b", ErrorEncolarPlantilla::PlantillaNoDisponible),
        (MARCA, "", ErrorEncolarPlantilla::PlantillaNoDisponible),
    ] {
        assert_eq!(
            encolar(&s, marca, "+51987654321", plantilla).await.unwrap_err(),
            esperado,
            "{plantilla}"
        );
    }
    // Un número desconectado no cuenta: con el primero apagado, se elige el segundo.
    m.con(|d| d.canales[0].1.estado = EstadoCanal::Desconectado);
    assert_eq!(
        encolar(&s, MARCA, "+51987654321", "recordatorio")
            .await
            .unwrap_err(),
        ErrorEncolarPlantilla::PlantillaNoDisponible
    );
    encolar(&s, MARCA, "+51987654321", "solo_b").await.unwrap();
    m.con(|d| d.canales[1].1.estado = EstadoCanal::Desconectado);
    assert_eq!(
        encolar(&s, MARCA, "+51987654321", "solo_b").await.unwrap_err(),
        ErrorEncolarPlantilla::SinNumero
    );
    assert_eq!(m.con(|d| d.encolados.len()), 1, "lo rechazado no dejó mensaje");
    assert_eq!(
        m.con(|d| d.llamadas_a_contactos),
        1,
        "solo el que sí se encoló buscó contacto"
    );
}

#[tokio::test]
async fn el_telefono_y_las_variables_malas_se_rechazan() {
    // Aceptación: 026-A20
    let (m, s) = mundo();
    assert_eq!(
        encolar(&s, MARCA, "987654321", "recordatorio").await.unwrap_err(),
        ErrorEncolarPlantilla::TelefonoInvalido
    );
    for malas in [
        vec!["".to_owned()],
        vec!["a".repeat(1025)],
        // Meta rechaza el salto de línea, la tabulación y más de 4 espacios seguidos en un parámetro (D15).
        vec!["uno\ndos".to_owned()],
        vec!["uno\tdos".to_owned()],
        vec!["uno     dos".to_owned()],
        (0..21).map(|n| n.to_string()).collect(),
    ] {
        let e = s
            .encolar(EMPRESA, MARCA, "+51987654321", "recordatorio", malas, None)
            .await
            .unwrap_err();
        assert!(matches!(e, ErrorEncolarPlantilla::VariablesInvalidas(_)), "{e:?}");
    }
    assert!(m.con(|d| d.encolados.is_empty()));
}

#[tokio::test]
async fn una_empresa_suspendida_o_ajena_no_encola_y_una_caida_se_informa() {
    // Aceptación: 026-A21
    // Seguridad: la marca de otra empresa no encuentra número (no se cruzan empresas) y una empresa suspendida no encola.
    let (m, s) = mundo();
    assert_eq!(
        s.encolar(OTRA_EMPRESA, MARCA, "+51987654321", "recordatorio", vec![], None)
            .await
            .unwrap_err(),
        ErrorEncolarPlantilla::SinNumero
    );
    assert_eq!(
        s.encolar(
            EmpresaId::desde(Uuid::from_u128(0xEEE)),
            MARCA,
            "+51987654321",
            "recordatorio",
            vec![],
            None,
        )
        .await
        .unwrap_err(),
        ErrorEncolarPlantilla::EmpresaNoExiste
    );
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Suspendida));
    assert_eq!(
        encolar(&s, MARCA, "+51987654321", "recordatorio")
            .await
            .unwrap_err(),
        ErrorEncolarPlantilla::EmpresaSuspendida
    );
    m.con(|d| d.empresas.insert(EMPRESA, EstadoEmpresa::Activa));
    m.con(|d| d.cae = true);
    assert_eq!(
        encolar(&s, MARCA, "+51987654321", "recordatorio")
            .await
            .unwrap_err(),
        ErrorEncolarPlantilla::Almacen(ErrorAlmacen::NoDisponible)
    );
    assert!(m.con(|d| d.encolados.is_empty()));
}

#[tokio::test]
async fn con_clave_el_mismo_pedido_devuelve_el_mismo_mensaje_y_no_encola_otro() {
    // Aceptación: 026-A25
    let (m, s) = mundo();
    let pedir = |clave: Option<&'static str>, telefono: &'static str| {
        s.encolar(
            EMPRESA,
            MARCA,
            telefono,
            "recordatorio",
            vec!["Ana".into()],
            clave,
        )
    };
    let primero = pedir(Some("cita-1"), "+51987654321").await.unwrap();
    // El reintento, aunque llegue con otro teléfono, devuelve el original: la clave identifica el pedido.
    assert_eq!(pedir(Some("cita-1"), "+51987654321").await.unwrap(), primero);
    assert_eq!(pedir(Some(" cita-1 "), "+51911111111").await.unwrap(), primero);
    assert_eq!(m.con(|d| d.encolados.len()), 1);
    assert_eq!(
        m.con(|d| d.llamadas_a_contactos),
        1,
        "el reintento no buscó contacto"
    );
    assert_eq!(m.auditoria(), vec![("sistema", "encolar_plantilla")]);
    // Otra clave es otro mensaje; sin clave no es idempotente.
    assert_ne!(pedir(Some("cita-2"), "+51987654321").await.unwrap(), primero);
    assert_ne!(pedir(None, "+51987654321").await.unwrap(), primero);
    assert_ne!(pedir(None, "+51987654321").await.unwrap(), primero);
    assert_eq!(m.con(|d| d.encolados.len()), 4);
    // La clave mala se rechaza y no deja nada.
    for mala in ["", "   ", "con\0nulo", &"a".repeat(201)] {
        let e = s
            .encolar(EMPRESA, MARCA, "+51987654321", "recordatorio", vec![], Some(mala))
            .await
            .unwrap_err();
        assert!(
            matches!(e, ErrorEncolarPlantilla::ClaveInvalida(_)),
            "{mala:?}: {e:?}"
        );
    }
    assert_eq!(m.con(|d| d.encolados.len()), 4);
}
