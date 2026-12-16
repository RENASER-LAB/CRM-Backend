//! Los interesados (spec 022-R9): las reglas puras del dominio junto con el puerto `EncolarInteres` y su doble. Todavía no hay caso
//! de uso (faltan sus tablas, ver la spec): esta prueba arma a mano el ciclo «decidir, encolar y marcar ofrecido» para fijar el
//! contrato que ese caso de uso tendrá que cumplir.
#![allow(clippy::unwrap_used)]

use kernel::{CanalId, EmpresaId, MarcaId, MensajeId};
use seguimiento_application::ports::outbound::{EncolarInteres, ErrorEncolarInteres};
use seguimiento_domain::{
    EstadoInteresado, EtapaInteres, HechosDeInteres, decidir, plantilla_de_interes, tope_alcanzado,
};
use std::sync::{Arc, Mutex};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(0xa));
const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(0x1));

/// Un mensaje encolado: teléfono, plantilla y variables.
type Mensaje = (String, String, Vec<String>);

/// El doble del puerto: anota cada mensaje encolado y puede fallar a pedido.
#[derive(Clone, Default)]
struct Cola {
    mensajes: Arc<Mutex<Vec<Mensaje>>>,
    sin_numero: bool,
}

impl EncolarInteres for Cola {
    async fn encolar(
        &self,
        _: EmpresaId,
        _: MarcaId,
        telefono: &str,
        plantilla: &str,
        variables: Vec<String>,
    ) -> Result<MensajeId, ErrorEncolarInteres> {
        if self.sin_numero {
            return Err(ErrorEncolarInteres::SinNumero);
        }
        let mut m = self.mensajes.lock().unwrap();
        m.push((telefono.to_owned(), plantilla.to_owned(), variables));
        Ok(MensajeId::desde(Uuid::from_u128(m.len() as u128)))
    }
}

/// Un interesado en memoria: su estado, su evento y el número que lo atiende.
struct Interesado {
    id: u128,
    nombre: &'static str,
    estado: EstadoInteresado,
    canal: Option<CanalId>,
}

fn hechos(i: &Interesado) -> HechosDeInteres {
    HechosDeInteres {
        interesado: Uuid::from_u128(i.id),
        evento_nombre: format!("Evento {}", i.id),
        inscrito: false,
        asistente_en_baja: false,
        vigente: true,
        codigo_campana: Some("abc12345".into()),
        canal: i.canal,
    }
}

/// Una vuelta del ciclo que tendrá el caso de uso: solo los que esperan entran a decidir, cada oferta se encola y sus eventos
/// pasan a `Ofrecido`.
async fn una_vuelta(
    cola: &Cola,
    gente: &mut [Interesado],
    ultimo_envio: Option<OffsetDateTime>,
    ahora: OffsetDateTime,
) {
    let esperando: Vec<_> = gente
        .iter()
        .filter(|i| i.estado.puede_ofrecerse())
        .map(hechos)
        .collect();
    let d = decidir(esperando, false, |_| tope_alcanzado(ultimo_envio, ahora));
    for oferta in d.ofertas {
        let nombres: Vec<&str> = oferta.eventos.iter().map(|e| e.evento_nombre.as_str()).collect();
        let (plantilla, variables) = plantilla_de_interes("Ana", &nombres, EtapaInteres::Datos, None);
        cola.encolar(EMPRESA, MARCA, "+51987654321", plantilla, variables)
            .await
            .unwrap();
        for e in &oferta.eventos {
            gente
                .iter_mut()
                .find(|i| Uuid::from_u128(i.id) == e.interesado)
                .unwrap()
                .estado = EstadoInteresado::Ofrecido;
        }
    }
}

#[tokio::test]
async fn un_evento_ya_ofrecido_nunca_se_vuelve_a_ofrecer_y_los_de_un_numero_salen_en_un_mensaje() {
    // Aceptación: 022-A12
    let cola = Cola::default();
    let ahora = OffsetDateTime::UNIX_EPOCH + Duration::days(20_000);
    let mut gente = vec![
        Interesado {
            id: 1,
            nombre: "Ana",
            estado: EstadoInteresado::Esperando,
            canal: None,
        },
        Interesado {
            id: 2,
            nombre: "Ana",
            estado: EstadoInteresado::Esperando,
            canal: None,
        },
    ];
    una_vuelta(&cola, &mut gente, None, ahora).await;
    assert_eq!(
        cola.mensajes.lock().unwrap().len(),
        1,
        "los dos eventos del mismo número van en un solo mensaje"
    );
    assert_eq!(cola.mensajes.lock().unwrap()[0].2[1], "Evento 1 o Evento 2");
    // Vuelve a llenar la landing y pasan 24 horas: el evento ya ofrecido no se ofrece otra vez.
    una_vuelta(&cola, &mut gente, None, ahora + Duration::hours(25)).await;
    assert_eq!(
        cola.mensajes.lock().unwrap().len(),
        1,
        "no hay un segundo mensaje por los mismos eventos"
    );
    // Uno nuevo sí sale, pero no antes de que pase el día del último mensaje por ese número.
    gente.push(Interesado {
        id: 3,
        nombre: "Ana",
        estado: EstadoInteresado::Esperando,
        canal: None,
    });
    una_vuelta(&cola, &mut gente, Some(ahora), ahora + Duration::hours(23)).await;
    assert_eq!(
        cola.mensajes.lock().unwrap().len(),
        1,
        "el tope de 24 horas lo detiene"
    );
    una_vuelta(&cola, &mut gente, Some(ahora), ahora + Duration::hours(24)).await;
    assert_eq!(cola.mensajes.lock().unwrap().len(), 2);
    assert!(
        gente.iter().all(|i| i.estado == EstadoInteresado::Ofrecido),
        "{}",
        gente[0].nombre
    );
}

#[tokio::test]
async fn si_el_numero_no_puede_enviar_el_error_llega_tal_cual_y_no_se_marca_nada() {
    // Aceptación: 022-A12
    let cola = Cola {
        sin_numero: true,
        ..Cola::default()
    };
    let e = cola
        .encolar(EMPRESA, MARCA, "+51987654321", "interes_evento", vec![])
        .await
        .unwrap_err();
    assert_eq!(e, ErrorEncolarInteres::SinNumero);
    assert!(cola.mensajes.lock().unwrap().is_empty());
}
