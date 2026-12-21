//! El receptor único con dobles de sus puertos (sin base ni red): parcial, completo, repetido, sin casilla, teléfono corregido,
//! caídas con y sin reintento, marca de prueba, campo trampa y tope. Los efectos (inscripción, filas de la Conversions API y
//! confirmación) son conjuntos: así se ve que no se duplican aunque se intenten de más.

#![allow(clippy::unwrap_used)]

use captacion_application::{
    Campanas, ConfigTope, Confirmaciones, ConsentimientoCampana, DatosCampana, Entregado, EnvioDeRespuestas,
    ErrorEntrega, ErrorEvaluar, ErrorRecepcion, EstadoRecepcion, Evaluado, EventIds, FalloConfirmacion,
    FilaDeSalida, FinRecuperacion, Inscripciones, OrigenPedido, PedidoRegistro, RegistroValidado, Reserva,
    ResultadoEntrega, Salida, Seguimiento, ServicioRegistro, TipoFila, TopeDeRegistros,
};
use kernel::{
    CampanaId, CanalConsentimiento, CoberturaConsentimiento, EmpresaId, ErrorAlmacen,
    FinalidadConsentimiento, MarcaId, PreguntaId,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use uuid::Uuid;

const CODIGO: &str = "abcdefgh";

fn empresa() -> EmpresaId {
    EmpresaId::desde(Uuid::from_u128(1))
}
fn campana() -> CampanaId {
    CampanaId::desde(Uuid::from_u128(2))
}

#[derive(Default)]
struct CampanasFalsas {
    solo_email: bool,
    manual: bool,
    pruebas: AtomicU32,
    marcas_invalidas: AtomicU32,
}

impl Campanas for CampanasFalsas {
    async fn ubicar(&self, codigo: &str) -> Result<Option<(EmpresaId, CampanaId)>, ErrorAlmacen> {
        Ok((codigo == CODIGO).then(|| (empresa(), campana())))
    }
    async fn datos(&self, _: EmpresaId, _: CampanaId) -> Result<Option<DatosCampana>, ErrorAlmacen> {
        Ok(Some(DatosCampana {
            marca: MarcaId::desde(Uuid::from_u128(3)),
            producto: Uuid::from_u128(4),
            fecha_evento: Some(Uuid::from_u128(5)),
            cuenta: Some(Uuid::from_u128(6)),
            pixel: Some(Uuid::from_u128(7)),
            codigo: CODIGO.into(),
            consentimiento: Some(ConsentimientoCampana {
                version: "v1".into(),
                texto: "Acepto".into(),
                cubre: vec![CoberturaConsentimiento {
                    finalidad: FinalidadConsentimiento::Promociones,
                    canal: if self.solo_email {
                        CanalConsentimiento::Email
                    } else {
                        CanalConsentimiento::Whatsapp
                    },
                }],
            }),
            plantilla_confirmacion: Some("confirmacion".into()),
        }))
    }
    /// Califica si ninguna respuesta dice «No» (la regla real la prueba el dominio de campañas).
    async fn evaluar(
        &self,
        _: EmpresaId,
        _: CampanaId,
        e: &EnvioDeRespuestas,
    ) -> Result<Evaluado, ErrorEvaluar> {
        let telefono = e
            .respuestas
            .iter()
            .find_map(|(_, v)| v.iter().find(|x| x.starts_with('9')).cloned());
        let Some(telefono) = telefono else {
            return Err(ErrorEvaluar::Dato {
                campo: "respuestas",
                motivo: "falta el WhatsApp".into(),
            });
        };
        let no = e.respuestas.iter().any(|(_, v)| v.iter().any(|x| x == "No"));
        Ok(Evaluado {
            fecha_elegida: None,
            nombre: "Ana".into(),
            telefono: format!("+51{telefono}"),
            correo: e
                .respuestas
                .iter()
                .flat_map(|(_, v)| v)
                .find(|x| x.contains('@'))
                .cloned(),
            respuestas: e
                .respuestas
                .iter()
                .map(|(id, v)| (PreguntaId::desde(*id), v.clone()))
                .collect(),
            calificado: (e.completo && !self.manual).then_some(!no),
            puntaje: (e.completo && !self.manual).then_some(0),
        })
    }
    async fn validar_prueba(
        &self,
        marca: &str,
        codigo: &str,
    ) -> Result<Option<(EmpresaId, CampanaId, kernel::UsuarioId)>, ErrorAlmacen> {
        Ok((marca == "buena" && codigo == CODIGO).then(|| {
            (
                empresa(),
                campana(),
                kernel::UsuarioId::desde(Uuid::from_u128(20)),
            )
        }))
    }
    async fn prueba_recibida(
        &self,
        _: EmpresaId,
        _: CampanaId,
        _: kernel::UsuarioId,
        _: Option<&str>,
    ) -> Result<(), ErrorAlmacen> {
        self.pruebas.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    async fn marca_invalida(&self, _: EmpresaId, _: CampanaId) -> Result<(), ErrorAlmacen> {
        self.marcas_invalidas.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// Seguimiento como la firma real: idempotente por `id_externo`; otro teléfono con el mismo id es `IdExternoDeOtroRegistro`.
#[derive(Default)]
struct SeguimientoFalso {
    fallo: Option<ErrorEntrega>,
    leads: Mutex<BTreeMap<Uuid, (Uuid, bool, String)>>,
    llamadas: AtomicU32,
}

impl Seguimiento for SeguimientoFalso {
    async fn registrar(&self, _: EmpresaId, r: &RegistroValidado) -> Result<Entregado, ErrorEntrega> {
        self.llamadas.fetch_add(1, Ordering::SeqCst);
        if let Some(e) = &self.fallo {
            return Err(e.clone());
        }
        let mut leads = self.leads.lock().unwrap();
        let resultado = match leads.get_mut(&r.registro_id) {
            None => {
                leads.insert(r.registro_id, (Uuid::now_v7(), r.completo, r.telefono.clone()));
                ResultadoEntrega::Creado { completo: r.completo }
            }
            Some((_, _, tel)) if *tel != r.telefono => return Err(ErrorEntrega::IdExternoDeOtroRegistro),
            Some((_, completo, _)) if !*completo && r.completo => {
                *completo = true;
                ResultadoEntrega::Completado
            }
            Some(_) => ResultadoEntrega::SinCambios,
        };
        let lead = leads[&r.registro_id].0;
        Ok(Entregado {
            lead,
            contacto: Uuid::from_u128(9),
            resultado,
        })
    }
}

/// Inscripciones idempotentes por (lead, fecha); `fallar` hace caer las próximas n.
#[derive(Default)]
struct InscripcionesFalsas {
    hechas: Mutex<BTreeSet<(Uuid, Uuid)>>,
    fallar: AtomicU32,
    cerrada: bool,
}

impl Inscripciones for InscripcionesFalsas {
    /// Simula el alta de la fecha elegida o una caída antes de la reserva.
    async fn inscribir(
        &self,
        _: &RegistroValidado,
        entrega: &Entregado,
        fecha: Uuid,
    ) -> Result<Reserva, ErrorAlmacen> {
        if self.cerrada {
            return Ok(Reserva::Cerrada);
        }
        if self.fallar.load(Ordering::SeqCst) > 0 {
            self.fallar.fetch_sub(1, Ordering::SeqCst);
            return Err(ErrorAlmacen::NoDisponible);
        }
        self.hechas.lock().unwrap().insert((entrega.lead, fecha));
        Ok(Reserva::Inscrita {
            evento: "Taller".into(),
            fecha: "Marzo".into(),
            sede: "Lima".into(),
        })
    }
}

#[derive(Default)]
struct ConfirmacionesFalsas {
    claves: Mutex<BTreeSet<String>>,
}

impl Confirmaciones for ConfirmacionesFalsas {
    async fn encolar(
        &self,
        _: EmpresaId,
        _: MarcaId,
        _: &str,
        _: &str,
        variables: Vec<String>,
        clave: &str,
    ) -> Result<(), FalloConfirmacion> {
        assert_eq!(variables, ["Ana", "Taller", "Marzo", "Lima"]);
        self.claves.lock().unwrap().insert(clave.to_owned());
        Ok(())
    }
}

/// Contenido, cierre y motivo de la fila que la cola falsa devuelve a la recuperación.
type FilaFalsa = (String, bool, Option<&'static str>);

/// La cola: única por (tipo, entidad), con su contenido y si se cerró.
#[derive(Default)]
struct SalidaFalsa {
    filas: Mutex<BTreeMap<(String, Uuid), FilaFalsa>>,
}

impl Salida for SalidaFalsa {
    /// Imita la lectura de la única fila de recuperación que creó encolar.
    async fn recuperacion(&self, _: EmpresaId, registro: Uuid) -> Result<Option<String>, ErrorAlmacen> {
        Ok(self
            .filas
            .lock()
            .unwrap()
            .get(&("RegistroCompleto".to_owned(), registro))
            .map(|f| f.0.clone()))
    }

    /// Como en PostgreSQL, solo el teléfono rechazado deja que se vuelva a ocupar la clave.
    async fn encolar(&self, f: &FilaDeSalida) -> Result<bool, ErrorAlmacen> {
        let mut filas = self.filas.lock().unwrap();
        let clave = (format!("{:?}", f.tipo), f.entidad);
        if let Some((_, _, error)) = filas.get(&clave)
            && (f.tipo != TipoFila::RegistroCompleto || *error != Some("registro_nuevo"))
        {
            return Ok(false);
        }
        filas.insert(clave, (f.contenido.clone(), false, None));
        Ok(true)
    }
    /// Un cierre tardío solo alcanza a la fila original abierta.
    async fn cerrar(
        &self,
        original: &FilaDeSalida,
        contenido: &str,
        error: Option<&'static str>,
    ) -> Result<(), ErrorAlmacen> {
        let clave = (format!("{:?}", original.tipo), original.entidad);
        if let Some(f) = self.filas.lock().unwrap().get_mut(&clave)
            && !f.1
            && f.0 == original.contenido
        {
            *f = (contenido.to_owned(), true, error);
        }
        Ok(())
    }
}

type Servicio = ServicioRegistro<
    CampanasFalsas,
    SeguimientoFalso,
    InscripcionesFalsas,
    ConfirmacionesFalsas,
    SalidaFalsa,
>;

fn servicio() -> Servicio {
    ServicioRegistro {
        campanas: CampanasFalsas::default(),
        seguimiento: SeguimientoFalso::default(),
        inscripciones: InscripcionesFalsas::default(),
        confirmaciones: ConfirmacionesFalsas::default(),
        salida: SalidaFalsa::default(),
        tope: TopeDeRegistros::nuevo(ConfigTope {
            a_la_vez: 5,
            por_minuto: 1_000,
        }),
    }
}

fn pedido(registro: Uuid, completo: bool, telefono: &str) -> PedidoRegistro {
    PedidoRegistro {
        codigo: CODIGO.into(),
        registro_id: registro,
        paso: if completo { 2 } else { 1 },
        completo,
        respuestas: vec![
            (Uuid::from_u128(10), vec![telefono.into()]),
            (Uuid::from_u128(11), vec!["Sí".into()]),
        ],
        origen: OrigenPedido {
            utm_source: Some("meta".into()),
            ..Default::default()
        },
        event_ids: EventIds {
            lead: Some("ev-lead".into()),
            complete_registration: Some("ev-cr".into()),
        },
        consentimiento_version: "v1".into(),
        acepta_privacidad: true,
        marca_prueba: None,
        trampa: None,
        calificado_navegador: Some(false),
        puntaje_navegador: None,
        ip: Some("203.0.113.7".into()),
        agente: Some("Navegador de prueba".into()),
        dominio: None,
    }
}

/// (inscripciones, filas de la Conversions API, confirmaciones, fila de recuperación cerrada).
fn efectos(s: &Servicio) -> (usize, usize, usize) {
    let conversiones = s
        .salida
        .filas
        .lock()
        .unwrap()
        .keys()
        .filter(|(t, _)| t != "RegistroCompleto")
        .count();
    (
        s.inscripciones.hechas.lock().unwrap().len(),
        conversiones,
        s.confirmaciones.claves.lock().unwrap().len(),
    )
}

fn recuperacion(s: &Servicio, registro: Uuid) -> Option<FilaFalsa> {
    s.salida
        .filas
        .lock()
        .unwrap()
        .get(&("RegistroCompleto".to_owned(), registro))
        .cloned()
}

#[tokio::test]
async fn un_parcial_solo_crea_el_lead_incompleto_sin_ningun_efecto() {
    // Aceptación: 024-A25
    let s = servicio();
    let r = Uuid::now_v7();
    s.recibir(pedido(r, false, "987654321")).await.unwrap();
    assert!(!s.seguimiento.leads.lock().unwrap()[&r].1);
    assert_eq!(efectos(&s), (0, 0, 0));
    assert!(
        recuperacion(&s, r).is_none(),
        "un parcial no deja fila de recuperación"
    );
}

#[tokio::test]
async fn parcial_y_luego_completo_completa_el_mismo_lead_y_los_efectos_salen_una_vez() {
    // Aceptación: 024-A54
    // Aceptación: 024-A23
    let s = servicio();
    let r = Uuid::now_v7();
    s.recibir(pedido(r, false, "987654321")).await.unwrap();
    s.recibir(pedido(r, true, "987654321")).await.unwrap();
    assert_eq!(s.seguimiento.leads.lock().unwrap().len(), 1, "el mismo lead");
    assert!(s.seguimiento.leads.lock().unwrap()[&r].1, "quedó completo");
    assert_eq!(
        efectos(&s),
        (1, 2, 1),
        "califica en el servidor aunque el navegador dijera que no"
    );
    let (contenido, cerrada, error) = recuperacion(&s, r).unwrap();
    assert!(cerrada && error.is_none());
    for dato in ["Ana", "987654321", "203.0.113.7", "meta"] {
        assert!(!contenido.contains(dato), "la fila cerrada no trae {dato}");
    }
}

#[tokio::test]
async fn completo_directo_y_repetido_no_duplican_nada() {
    // Aceptación: 024-A55
    // Aceptación: 024-A56
    // Aceptación: 024-A78
    let s = servicio();
    let r = Uuid::now_v7();
    s.recibir(pedido(r, true, "987654321")).await.unwrap();
    assert_eq!(efectos(&s), (1, 2, 1));
    s.recibir(pedido(r, true, "987654321")).await.unwrap();
    assert_eq!(
        s.seguimiento.llamadas.load(Ordering::SeqCst),
        2,
        "el reintento llega a seguimiento (SinCambios)"
    );
    assert_eq!(
        efectos(&s),
        (1, 2, 1),
        "los efectos se intentan otra vez y no se duplican"
    );
}

#[tokio::test]
async fn un_parcial_tardio_no_cambia_nada_ni_dispara_efectos() {
    // Aceptación: 024-A57
    let s = servicio();
    let r = Uuid::now_v7();
    s.recibir(pedido(r, true, "987654321")).await.unwrap();
    let antes = efectos(&s);
    s.recibir(pedido(r, false, "987654321")).await.unwrap();
    s.recibir(pedido(r, false, "987654321")).await.unwrap();
    assert!(s.seguimiento.leads.lock().unwrap()[&r].1, "sigue completo");
    assert_eq!(efectos(&s), antes);
}

#[tokio::test]
async fn sin_casilla_es_422_y_no_se_guarda_nada() {
    // Aceptación: 024-A58
    let s = servicio();
    let r = Uuid::now_v7();
    let mut p = pedido(r, true, "987654321");
    p.acepta_privacidad = false;
    assert_eq!(s.recibir(p).await, Err(ErrorRecepcion::SinCasilla));
    assert_eq!(s.seguimiento.llamadas.load(Ordering::SeqCst), 0);
    assert!(
        s.salida.filas.lock().unwrap().is_empty(),
        "ni la fila de recuperación"
    );
}

#[tokio::test]
async fn telefono_corregido_con_el_mismo_registro_es_409_registro_nuevo() {
    // Aceptación: 024-A59
    let s = servicio();
    let r = Uuid::now_v7();
    s.recibir(pedido(r, false, "987654321")).await.unwrap();
    assert_eq!(
        s.recibir(pedido(r, true, "912345678")).await,
        Err(ErrorRecepcion::RegistroNuevo)
    );
    assert_eq!(
        s.seguimiento.leads.lock().unwrap().len(),
        1,
        "el lead del teléfono viejo se queda"
    );
    let (contenido, cerrada, error) = recuperacion(&s, r).unwrap();
    assert!(cerrada && error == Some("registro_nuevo") && !contenido.contains("912345678"));
    // La página reenvía con otro registro_id y completa.
    s.recibir(pedido(Uuid::now_v7(), true, "912345678"))
        .await
        .unwrap();
    assert_eq!(s.seguimiento.leads.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn caida_entre_completado_y_la_inscripcion_con_reintento_recupera_los_efectos() {
    // Aceptación: 024-A60
    // Aceptación: 024-A29
    let s = servicio();
    let r = Uuid::now_v7();
    s.inscripciones.fallar.store(1, Ordering::SeqCst);
    assert_eq!(
        s.recibir(pedido(r, true, "987654321")).await,
        Err(ErrorRecepcion::Almacen(ErrorAlmacen::NoDisponible))
    );
    assert!(s.seguimiento.leads.lock().unwrap()[&r].1, "el lead no se pierde");
    assert!(
        !recuperacion(&s, r).unwrap().1,
        "la fila de recuperación sigue abierta"
    );
    s.recibir(pedido(r, true, "987654321")).await.unwrap();
    assert_eq!(efectos(&s), (1, 2, 1));
    assert!(recuperacion(&s, r).unwrap().1);
}

#[tokio::test]
async fn caida_sin_reintento_la_repite_el_trabajador_y_borra_los_datos() {
    // Aceptación: 024-A61
    let s = servicio();
    let r = Uuid::now_v7();
    s.inscripciones.fallar.store(1, Ordering::SeqCst);
    let _ = s.recibir(pedido(r, true, "987654321")).await;
    let (contenido, cerrada, _) = recuperacion(&s, r).unwrap();
    assert!(
        !cerrada && contenido.contains("987654321"),
        "mientras no termina, la fila tiene lo necesario para repetir"
    );
    let FinRecuperacion::Hecho(final_) = s.recuperar(empresa(), r, &contenido).await else {
        panic!("debía recuperarse")
    };
    assert!(!final_.contains("987654321") && !final_.contains("Ana"));
    assert_eq!(efectos(&s), (1, 2, 1));
    // Repetirla otra vez no duplica nada.
    let _ = s.recuperar(empresa(), r, &contenido).await;
    assert_eq!(efectos(&s), (1, 2, 1));
}

#[tokio::test]
async fn quien_no_califica_entra_a_seguimiento_pero_sin_efectos() {
    let s = servicio();
    let r = Uuid::now_v7();
    let mut p = pedido(r, true, "987654321");
    p.respuestas.push((Uuid::from_u128(12), vec!["No".into()]));
    s.recibir(p).await.unwrap();
    assert!(s.seguimiento.leads.lock().unwrap().contains_key(&r));
    assert_eq!(efectos(&s), (0, 0, 0));
}

#[tokio::test]
async fn la_marca_de_prueba_valida_no_llega_a_seguimiento_y_la_invalida_deja_rastro() {
    // Aceptación: 024-A6
    // Aceptación: 024-A7
    let s = servicio();
    let mut p = pedido(Uuid::now_v7(), true, "987654321");
    p.marca_prueba = Some("buena".into());
    s.recibir(p).await.unwrap();
    assert_eq!(s.campanas.pruebas.load(Ordering::SeqCst), 1);
    assert_eq!(s.seguimiento.llamadas.load(Ordering::SeqCst), 0);
    assert_eq!(efectos(&s), (0, 0, 0));
    let mut p = pedido(Uuid::now_v7(), true, "987654321");
    p.marca_prueba = Some("vencida".into());
    s.recibir(p).await.unwrap();
    assert_eq!(s.campanas.marcas_invalidas.load(Ordering::SeqCst), 1);
    assert_eq!(
        s.seguimiento.llamadas.load(Ordering::SeqCst),
        1,
        "se trata como registro normal"
    );
}

#[tokio::test]
async fn trampa_version_codigo_y_tope() {
    // Aceptación: 024-A28
    // Aceptación: 024-A26
    let s = servicio();
    let mut p = pedido(Uuid::now_v7(), true, "987654321");
    p.trampa = Some("http://spam".into());
    assert_eq!(s.recibir(p).await, Ok(EstadoRecepcion::Recibido));
    assert_eq!(
        s.seguimiento.llamadas.load(Ordering::SeqCst),
        0,
        "el campo trampa no crea nada"
    );
    let mut p = pedido(Uuid::now_v7(), true, "987654321");
    p.consentimiento_version = "v0".into();
    assert!(matches!(
        s.recibir(p).await,
        Err(ErrorRecepcion::DatoInvalido {
            campo: "consentimiento_version",
            ..
        })
    ));
    let mut p = pedido(Uuid::now_v7(), true, "987654321");
    p.codigo = "zzzzzzzz".into();
    assert_eq!(s.recibir(p).await, Err(ErrorRecepcion::NoExiste));
    let limitado = ServicioRegistro {
        tope: TopeDeRegistros::nuevo(ConfigTope {
            a_la_vez: 5,
            por_minuto: 1,
        }),
        ..servicio()
    };
    limitado
        .recibir(pedido(Uuid::now_v7(), false, "987654321"))
        .await
        .unwrap();
    assert!(matches!(
        limitado.recibir(pedido(Uuid::now_v7(), false, "987654321")).await,
        Err(ErrorRecepcion::Demasiados { .. })
    ));
}

/// La misma solicitud conserva el resultado original aunque la regla aparezca o desaparezca entre intentos.
#[tokio::test]
async fn reintento_con_regla_recuperada_o_ausente_respeta_el_primer_resultado() {
    // Aceptación: 024-A49
    // Seguridad: recuperar el paquete en un reintento nunca califica una inscripción dejada para revisión.
    for (manual, interrumpido) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut s = servicio();
        let id = Uuid::now_v7();
        s.campanas.manual = manual;
        let estado = if manual {
            EstadoRecepcion::Revision
        } else {
            EstadoRecepcion::Recibido
        };
        assert_eq!(
            s.recibir(pedido(id, false, "987654321")).await,
            Ok(EstadoRecepcion::Recibido)
        );
        let esperado = if manual { (0, 0, 0) } else { (1, 2, 1) };
        if interrumpido {
            s.seguimiento.fallo = Some(ErrorEntrega::Almacen(ErrorAlmacen::NoDisponible));
            assert!(s.recibir(pedido(id, true, "987654321")).await.is_err());
            assert!(!recuperacion(&s, id).unwrap().1);
            s.seguimiento.fallo = None;
        } else {
            assert_eq!(s.recibir(pedido(id, true, "987654321")).await, Ok(estado));
            assert_eq!(efectos(&s), esperado);
        }
        s.campanas.manual = !manual;
        assert_eq!(s.recibir(pedido(id, true, "987654321")).await, Ok(estado));
        assert_eq!(efectos(&s), esperado);
        assert_eq!(s.seguimiento.leads.lock().unwrap().len(), 1);
        assert_eq!(
            s.recibir(pedido(id, true, "987654322")).await,
            Err(ErrorRecepcion::RegistroNuevo)
        );
    }
}

/// Un reintento no puede reescribir la calificación usada por el receptor para sus efectos.
#[tokio::test]
async fn un_reintento_alterado_no_convierte_un_lead_descalificado() {
    // Seguridad: no se aceptan otras respuestas bajo la clave de un registro ya cerrado.
    let s = servicio();
    let id = Uuid::now_v7();
    let mut inicial = pedido(id, true, "987654321");
    inicial.respuestas.push((Uuid::from_u128(12), vec!["No".into()]));
    s.recibir(inicial).await.unwrap();
    let repetido = s.recibir(pedido(id, true, "987654321")).await;
    assert_eq!(repetido, Err(ErrorRecepcion::RegistroNuevo));
    assert_eq!(efectos(&s), (0, 0, 0));
}

/// Otro teléfono no puede cerrar el trabajo de recuperación que dejó un registro interrumpido.
#[tokio::test]
async fn cambiar_el_telefono_no_cierra_la_recuperacion_ajena() {
    // Seguridad: el trabajador todavía puede recuperar el envío original tras un conflicto.
    let s = servicio();
    let id = Uuid::now_v7();
    s.inscripciones.fallar.store(1, Ordering::SeqCst);
    assert!(s.recibir(pedido(id, true, "987654321")).await.is_err());
    let antes = recuperacion(&s, id).unwrap();
    let otro = s.recibir(pedido(id, true, "987654322")).await;
    assert_eq!(otro, Err(ErrorRecepcion::RegistroNuevo));
    assert_eq!(recuperacion(&s, id), Some(antes.clone()));
    assert!(matches!(
        s.recuperar(empresa(), id, &antes.0).await,
        FinRecuperacion::Hecho(_)
    ));
    assert_eq!(efectos(&s), (1, 2, 1));
}

/// La cobertura de la casilla limita los canales que puede usar la confirmación de inscripción.
#[tokio::test]
async fn aceptar_solo_email_no_autoriza_whatsapp() {
    // Seguridad: la plantilla configurada no reemplaza el consentimiento del contacto.
    let mut s = servicio();
    s.campanas.solo_email = true;
    s.recibir(pedido(Uuid::now_v7(), true, "987654321"))
        .await
        .unwrap();
    assert_eq!(efectos(&s), (1, 2, 0));
}

/// El enlace firmado no salta las comprobaciones que validan el paso 6 de la landing.
#[tokio::test]
async fn una_prueba_parcial_o_con_consentimiento_viejo_no_acredita_el_paso() {
    // Seguridad: ni la marca de prueba permite acreditar una versión de consentimiento distinta.
    let s = servicio();
    let mut parcial = pedido(Uuid::now_v7(), false, "987654321");
    parcial.marca_prueba = Some("buena".into());
    s.recibir(parcial).await.unwrap();
    let mut viejo = pedido(Uuid::now_v7(), true, "987654321");
    viejo.marca_prueba = Some("buena".into());
    viejo.consentimiento_version = "anterior".into();
    assert!(matches!(
        s.recibir(viejo).await,
        Err(ErrorRecepcion::DatoInvalido {
            campo: "consentimiento_version",
            ..
        })
    ));
    assert_eq!(s.campanas.pruebas.load(Ordering::SeqCst), 0);
    assert_eq!(s.seguimiento.llamadas.load(Ordering::SeqCst), 0);
}

/// Los errores de seguimiento se traducen sin filtrar detalles del contacto ni emitir confirmaciones.
#[tokio::test]
async fn con_error_de_seguimiento_no_salen_efectos_y_solo_se_reintenta_el_almacen() {
    // Aceptación: 024-A27
    for (fallo, esperado, reintentar) in [
        (ErrorEntrega::SinConsentimiento, ErrorRecepcion::SinCasilla, false),
        (ErrorEntrega::EmpresaNoDisponible, ErrorRecepcion::NoExiste, false),
        (
            ErrorEntrega::DatoInvalido("telefono"),
            ErrorRecepcion::DatoInvalido {
                campo: "telefono",
                motivo: "el dato no es válido".into(),
            },
            false,
        ),
        (
            ErrorEntrega::Almacen(ErrorAlmacen::NoDisponible),
            ErrorRecepcion::Almacen(ErrorAlmacen::NoDisponible),
            true,
        ),
    ] {
        let mut s = servicio();
        s.seguimiento.fallo = Some(fallo);
        let id = Uuid::now_v7();
        let esperado = Err(esperado);
        for _ in 0..2 {
            assert_eq!(s.recibir(pedido(id, true, "987654321")).await, esperado);
        }
        assert_eq!(
            s.seguimiento.llamadas.load(Ordering::SeqCst),
            if reintentar { 2 } else { 1 }
        );
        assert_eq!(efectos(&s), (0, 0, 0));
        let (contenido, cerrada, motivo) = recuperacion(&s, id).unwrap();
        if reintentar {
            assert!(!cerrada);
            assert!(motivo.is_none());
        } else {
            assert!(motivo.is_some());
            assert!(!contenido.contains("987654321"));
        }
    }
}

/// Se rechaza el cambio de teléfono sin bloquear la finalización del parcial original.
#[tokio::test]
async fn un_telefono_rechazado_no_bloquea_el_parcial_del_telefono_original() {
    // Aceptación: 024-A54 024-A56 024-A59
    let s = servicio();
    let r = Uuid::now_v7();
    s.recibir(pedido(r, false, "987654321")).await.unwrap();
    assert_eq!(
        s.recibir(pedido(r, true, "912345678")).await,
        Err(ErrorRecepcion::RegistroNuevo)
    );
    assert!(!s.seguimiento.leads.lock().unwrap()[&r].1);
    assert_eq!(efectos(&s), (0, 0, 0));
    for _ in 0..2 {
        s.recibir(pedido(r, true, "987654321")).await.unwrap();
    }
    assert!(s.seguimiento.leads.lock().unwrap()[&r].1);
    assert_eq!(efectos(&s), (1, 2, 1));
    let (contenido, cerrada, error) = recuperacion(&s, r).unwrap();
    assert!(cerrada && error.is_none() && !contenido.contains("987654321"));
    assert_eq!(
        s.recibir(pedido(r, true, "912345678")).await,
        Err(ErrorRecepcion::RegistroNuevo)
    );
}

/// Recuperar devuelve el resultado al trabajador, el único que puede cerrar con su intento.
#[tokio::test]
async fn recuperar_no_cierra_por_fuera_del_arriendo_del_trabajador() {
    // Aceptación: 024-A61
    let s = servicio();
    let id = Uuid::now_v7();
    s.inscripciones.fallar.store(1, Ordering::SeqCst);
    assert!(s.recibir(pedido(id, true, "987654321")).await.is_err());
    let previa = recuperacion(&s, id).unwrap();
    assert!(matches!(
        s.recuperar(empresa(), id, &previa.0).await,
        FinRecuperacion::Hecho(_)
    ));
    assert_eq!(recuperacion(&s, id), Some(previa));
    assert_eq!(efectos(&s), (1, 2, 1));
}

/// El trabajador descarta una fila incoherente antes de llevar el registro a seguimiento.
#[tokio::test]
async fn recuperar_rechaza_otra_empresa_otro_registro_y_un_parcial_sin_efectos() {
    // Seguridad: la fila de recuperación define la empresa y el registro, aunque el contenido diga otra cosa.
    let s = servicio();
    let id = Uuid::now_v7();
    s.inscripciones.fallar.store(1, Ordering::SeqCst);
    assert!(s.recibir(pedido(id, true, "987654321")).await.is_err());
    let (contenido, _, _) = recuperacion(&s, id).unwrap();
    let mut parcial: RegistroValidado = serde_json::from_str(&contenido).unwrap();
    parcial.completo = false;
    let parcial = serde_json::to_string(&parcial).unwrap();
    let llamadas = s.seguimiento.llamadas.load(Ordering::SeqCst);
    let resultados = [
        s.recuperar(EmpresaId::desde(Uuid::now_v7()), id, &contenido)
            .await,
        s.recuperar(empresa(), Uuid::now_v7(), &contenido).await,
        s.recuperar(empresa(), id, &parcial).await,
    ];
    assert_eq!(s.seguimiento.llamadas.load(Ordering::SeqCst), llamadas);
    assert_eq!(efectos(&s), (0, 0, 0));
    for fin in resultados {
        assert_eq!(fin, FinRecuperacion::Imposible("contenido_ilegible", "{}".into()));
    }
}

/// Un evento cerrado conserva el 404 al repetir la misma entrega. Otra huella sí exige una nueva clave.
#[tokio::test]
async fn un_registro_cerrado_mantiene_el_error_original_sin_repetir_la_entrega() {
    // Aceptación: 024-A27
    let mut s = servicio();
    s.inscripciones.cerrada = true;
    let id = Uuid::now_v7();
    for _ in 0..2 {
        assert_eq!(
            s.recibir(pedido(id, true, "987654321")).await,
            Err(ErrorRecepcion::NoExiste)
        );
    }
    assert_eq!(
        s.recibir(pedido(id, true, "912345678")).await,
        Err(ErrorRecepcion::RegistroNuevo)
    );
    assert_eq!(s.seguimiento.llamadas.load(Ordering::SeqCst), 1);
    assert_eq!(efectos(&s), (0, 0, 0));
}

/// La página solo cambia la clave por una discrepancia real. Agotar intentos conserva la clave del lead.
#[tokio::test]
async fn agotar_la_recuperacion_no_pide_un_registro_nuevo() {
    let s = servicio();
    let id = Uuid::now_v7();
    s.inscripciones.fallar.store(1, Ordering::SeqCst);
    let _ = s.recibir(pedido(id, true, "987654321")).await;
    let (contenido, _, _) = recuperacion(&s, id).unwrap();
    let cierre = Servicio::sin_datos(&contenido);
    s.salida.filas.lock().unwrap().insert(
        ("RegistroCompleto".to_owned(), id),
        (cierre, true, Some("tope_de_intentos")),
    );
    assert_eq!(
        s.recibir(pedido(id, true, "987654321")).await,
        Err(ErrorRecepcion::Almacen(ErrorAlmacen::NoDisponible))
    );
    assert_eq!(s.seguimiento.llamadas.load(Ordering::SeqCst), 1);
}

/// La recuperación usa los identificadores originales y conserva solamente los hashes de contacto en las conversiones.
#[tokio::test]
async fn conversiones_conservan_ids_y_normalizan_contacto_antes_de_encolar() {
    // Aceptación: 024-A38
    // Seguridad: el teléfono y el correo en claro nunca aparecen en las conversiones.
    let s = servicio();
    let mut p = pedido(Uuid::now_v7(), true, "987654321");
    p.respuestas
        .push((Uuid::from_u128(12), vec![" Ana@EXAMPLE.test  ".into()]));
    p.origen.fbp = Some("fb.1.123.456".into());
    p.origen.fbc = Some("fb.1.234.567".into());
    s.recibir(p.clone()).await.unwrap();
    p.event_ids = EventIds::default();
    s.recibir(p).await.unwrap();
    let filas = s.salida.filas.lock().unwrap();
    assert_eq!(filas.len(), 3);
    for ((tipo, _), (contenido, _, _)) in filas.iter() {
        if tipo == "RegistroCompleto" {
            continue;
        }
        assert!(!contenido.contains("987654321") && !contenido.contains('@'));
        let evento: serde_json::Value = serde_json::from_str(contenido).unwrap();
        let (nombre, id) = if tipo == "MetaLead" {
            ("Lead", "ev-lead")
        } else {
            ("CompleteRegistration", "ev-cr")
        };
        assert_eq!(evento["event_name"], nombre);
        assert_eq!(evento["event_id"], id);
        assert_eq!(
            evento["ph"],
            "ca3aa181df6be91bcad829fb33c2e39355182dd55eb4c9c807785059a0e19812"
        );
        assert_eq!(
            evento["em"],
            "ffc4b5d8fdf3544b2b24dba46e76a12a1fffb6d7561509033b0ea5eef0033eab"
        );
        assert_eq!(evento["client_user_agent"], "Navegador de prueba");
        assert_eq!(evento["client_ip_address"], "203.0.113.7");
        assert_eq!(evento["fbp"], "fb.1.123.456");
        assert_eq!(evento["fbc"], "fb.1.234.567");
        assert_eq!(evento["cuenta"], Uuid::from_u128(6).to_string());
        assert_eq!(evento["pixel"], Uuid::from_u128(7).to_string());
    }
}
