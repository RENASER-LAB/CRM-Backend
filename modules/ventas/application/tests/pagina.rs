//! La página de pago (spec 029): qué ve quien abre su enlace, qué captura se acepta y que nada suyo confirma un pago por sí solo.
#![allow(clippy::unwrap_used, clippy::panic)]

mod comun;

use comun::{CapturasMem, EmpresaDoble, Memoria, RelojFijo, ahora, empresa};
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, MarcaId};
use std::sync::{Arc, Mutex};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use ventas_api::{EnlacePagoId, PedidoId};
use ventas_application::ports::outbound::{
    ActualizarPedido, Cambio, CrearPedido, EnlaceAbierto, ErrorGuardar, EstadoEmpresa, LeerDatosDeCobro,
    LeerEnlacePorCodigo, LeerNombreDeMarca, Objetivo, PedidoCargado, PedidoPorGuardar,
};
use ventas_application::{
    CapturaDePagina, CapturaPublica, ErrorServicioVentas, ErrorVentas, PaginaPublica, PaginaVista,
    ServicioCapturasDePagina, ServicioPaginaDePago,
};
use ventas_domain::{
    CodigoDePago, CuentaBancaria, CuentaYape, DatosDeCobro, EstadoPago, ItemPedido, MedioCobro, Moneda,
    Monto, Pago, Pedido, Via,
};

const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0];

/// El código del enlace de las pruebas.
fn codigo() -> String {
    "ab".repeat(32)
}

fn pen(centimos: i64) -> Monto {
    Monto::nuevo(centimos, Moneda::Pen).unwrap()
}

/// El mismo almacén para la consulta y el comando.
#[derive(Clone)]
struct Compartido(Arc<ConEnlace>);

/// El almacén en memoria más el enlace de las pruebas.
struct ConEnlace {
    memoria: Memoria,
    pedido: PedidoId,
    monto: Monto,
    vence_en: Option<OffsetDateTime>,
    /// Hace que la búsqueda no vea la captura por revisar: así llega quien leyó justo antes que el otro envío.
    lectura_vieja: bool,
    /// Quién registró cada cambio, en qué empresa y con qué enlace.
    registrados: Mutex<Vec<(Autor, EmpresaId, Option<EnlacePagoId>)>>,
}

impl LeerEnlacePorCodigo for Compartido {
    /// El enlace por S/ 280, si el código es el suyo, con las cifras del pedido en memoria.
    async fn por_codigo(&self, c: &CodigoDePago) -> Result<Option<EnlaceAbierto>, ErrorAlmacen> {
        if c.como_texto() != codigo() {
            return Ok(None);
        }
        let p = self.0.memoria.pedido(self.0.pedido);
        let pagado = p
            .pagos
            .iter()
            .filter(|x| !self.0.lectura_vieja && x.cuenta())
            .map(|x| x.monto().centimos())
            .sum();
        Ok(Some(EnlaceAbierto {
            empresa: empresa(),
            pedido: self.0.pedido,
            enlace: EnlacePagoId::desde(Uuid::from_u128(70)),
            marca: Some(MarcaId::desde(Uuid::from_u128(7))),
            concepto: "Taller de ventas".into(),
            monto: self.0.monto,
            pagado_por_enlace: pen(pagado),
            vence_en: self.0.vence_en,
            estado_pedido: p.pedido.estado(),
            total: p.pedido.total(),
            pagado: pen(pagado),
            por_revisar: !self.0.lectura_vieja
                && p.pagos.iter().any(|x| x.estado() == EstadoPago::PorRevisar),
        }))
    }
}

impl ActualizarPedido for Compartido {
    /// Lo mismo que [`Memoria`], y anota quién lo pidió.
    async fn sobre_pedido<F>(
        &self,
        autor: &Autor,
        e: EmpresaId,
        objetivo: Objetivo,
        decidir: F,
    ) -> Result<Cambio, ErrorGuardar>
    where
        F: FnOnce(&PedidoCargado, Uuid) -> Result<Cambio, ErrorVentas> + Send,
    {
        let cambio = self.0.memoria.sobre_pedido(autor, e, objetivo, decidir).await?;
        if let Cambio::PagoRegistrado { enlace, .. } = &cambio {
            self.0
                .registrados
                .lock()
                .unwrap()
                .push((autor.clone(), e, *enlace));
        }
        Ok(cambio)
    }
}

struct Cobros(DatosDeCobro);

impl LeerDatosDeCobro for Cobros {
    /// Los datos fijos de la prueba.
    async fn datos_de_cobro(&self, _: EmpresaId, _: Option<MarcaId>) -> Result<DatosDeCobro, ErrorAlmacen> {
        Ok(self.0.clone())
    }
}

struct Marcas;

impl LeerNombreDeMarca for Marcas {
    /// Siempre la misma marca.
    async fn nombre_de_marca(&self, _: EmpresaId, _: MarcaId) -> Result<Option<String>, ErrorAlmacen> {
        Ok(Some("Escuela Renaser".into()))
    }
}

/// La página completa: ver y subir la captura sobre el mismo almacén.
struct Pagina {
    almacen: Arc<ConEnlace>,
    consulta: ServicioPaginaDePago<Compartido, EmpresaDoble, Cobros, Marcas, RelojFijo>,
    comando: ServicioCapturasDePagina<Compartido, EmpresaDoble, Cobros, CapturasMem, RelojFijo>,
}

impl Pagina {
    async fn ver(&self, codigo: &str) -> Result<PaginaVista, ErrorServicioVentas> {
        self.consulta.ver(codigo).await
    }

    async fn subir_captura(&self, codigo: &str, c: CapturaDePagina) -> Result<(), ErrorServicioVentas> {
        self.comando.subir_captura(codigo, c).await
    }

    fn almacen(&self) -> &ConEnlace {
        &self.almacen
    }

    fn capturas(&self) -> &CapturasMem {
        self.comando.capturas()
    }
}

/// Solo Yape ofrecido, con una cuenta guardada que no se ofrece.
fn solo_yape() -> DatosDeCobro {
    let yape = CuentaYape::nueva("987654321", "Renaser", None).unwrap();
    let cuenta = CuentaBancaria::nueva("BCP", Moneda::Pen, "1911234567", None, "Renaser").unwrap();
    DatosDeCobro::nuevos(Some(yape), vec![cuenta], vec![MedioCobro::Yape]).unwrap()
}

/// La página con un pedido de S/ 280 y su enlace, que vence en un día, en una empresa en ese estado.
async fn pagina_con(
    estado: Option<EstadoEmpresa>,
    cobros: DatosDeCobro,
    cambiar: impl FnOnce(&mut ConEnlace),
) -> Pagina {
    let memoria = Memoria::default();
    let item = ItemPedido::nuevo(Uuid::from_u128(3), 1, pen(28_000), pen(0)).unwrap();
    let pedido = Pedido::nuevo(Moneda::Pen, vec![item]).unwrap();
    let nuevo = PedidoPorGuardar {
        pedido: &pedido,
        contacto: ContactoId::desde(Uuid::from_u128(4)),
        oportunidad: None,
        creado_por: None,
    };
    let guardado = memoria
        .crear_pedido(&Autor::sistema(), empresa(), nuevo)
        .await
        .unwrap();
    let mut almacen = ConEnlace {
        memoria,
        pedido: guardado.id,
        monto: pen(28_000),
        vence_en: Some(ahora() + Duration::days(1)),
        lectura_vieja: false,
        registrados: Mutex::default(),
    };
    cambiar(&mut almacen);
    let almacen = Arc::new(almacen);
    let enlaces = || Compartido(Arc::clone(&almacen));
    Pagina {
        consulta: ServicioPaginaDePago::nuevo(
            enlaces(),
            EmpresaDoble(estado),
            Cobros(cobros.clone()),
            Marcas,
            RelojFijo,
        ),
        comando: ServicioCapturasDePagina::nuevo(
            enlaces(),
            EmpresaDoble(estado),
            Cobros(cobros),
            CapturasMem::default(),
            RelojFijo,
        ),
        almacen,
    }
}

/// Como [`pagina_con`], cobrando solo con Yape.
async fn pagina_en(estado: Option<EstadoEmpresa>, cambiar: impl FnOnce(&mut ConEnlace)) -> Pagina {
    pagina_con(estado, solo_yape(), cambiar).await
}

async fn pagina() -> Pagina {
    pagina_en(Some(EstadoEmpresa::Activa), |_| {}).await
}

/// Una captura válida de Yape sin monto escrito.
fn captura() -> CapturaDePagina {
    CapturaDePagina {
        medio: "yape".into(),
        monto_centimos: None,
        content_type: "image/png".into(),
        bytes: PNG.to_vec(),
    }
}

/// Entra por pasarela un pago aprobado al pedido.
async fn entra_un_pago(a: &ConEnlace, centimos: i64) {
    let objetivo = Objetivo::Pedido(a.pedido);
    a.memoria
        .sobre_pedido(&Autor::sistema(), empresa(), objetivo, |_, id| {
            Ok(Cambio::PagoRegistrado {
                pago: Pago::recibir(id, Via::Niubiz, pen(centimos), ahora()),
                enlace: None,
                id_externo: None,
                comprobante: None,
            })
        })
        .await
        .unwrap();
}

/// Cuántos pagos y cuántas imágenes quedaron.
fn guardado(p: &Pagina) -> (usize, usize) {
    let a = p.almacen();
    (
        a.memoria.pedido(a.pedido).pagos.len(),
        p.capturas().guardadas.lock().unwrap().len(),
    )
}

#[tokio::test]
async fn muestra_que_se_cobra_y_solo_los_medios_ofrecidos() {
    // Aceptación: 029-R1 y 029-R6
    let v = pagina().await.ver(&codigo()).await.unwrap();
    assert_eq!(
        (v.estado, v.por_pagar_centimos, v.moneda),
        ("por_pagar", 28_000, "PEN")
    );
    assert_eq!(v.marca.as_deref(), Some("Escuela Renaser"));
    assert_eq!(v.concepto, "Taller de ventas");
    assert_eq!(v.medios, ["yape"]);
    assert_eq!(v.yape.unwrap().celular, "987654321");
    assert!(v.cuentas.is_empty(), "la cuenta guardada no se ofrece");
}

#[tokio::test]
async fn un_codigo_malo_inexistente_o_de_empresa_suspendida_responde_lo_mismo() {
    // Seguridad: quien prueba códigos no distingue uno mal escrito de uno que no abre.
    let no_existe = ErrorServicioVentas::NoExiste("el enlace");
    let p = pagina().await;
    for malo in ["", "x", &"cd".repeat(32), "' OR 1=1 --"] {
        assert_eq!(p.ver(malo).await.unwrap_err(), no_existe, "{malo}");
        assert_eq!(
            p.subir_captura(malo, captura()).await.unwrap_err(),
            no_existe,
            "{malo}"
        );
    }
    for estado in [Some(EstadoEmpresa::Suspendida), None] {
        let p = pagina_en(estado, |_| {}).await;
        assert_eq!(p.ver(&codigo()).await.unwrap_err(), no_existe);
        assert_eq!(
            p.subir_captura(&codigo(), captura()).await.unwrap_err(),
            no_existe
        );
        assert_eq!(guardado(&p), (0, 0));
    }
}

#[tokio::test]
async fn la_captura_queda_por_revisar_y_no_confirma_el_pedido() {
    // Aceptación: 029-R3. Seguridad: nadie se aprueba su propio pago desde la página.
    let p = pagina().await;
    p.subir_captura(&codigo(), captura()).await.unwrap();
    let v = p.ver(&codigo()).await.unwrap();
    assert_eq!((v.estado, v.por_pagar_centimos), ("en_revision", 0));
    assert!(v.medios.is_empty() && v.yape.is_none());
    let a = p.almacen();
    let pedido = a.memoria.pedido(a.pedido);
    let pago = pedido.pagos[0];
    assert_eq!(
        (pago.estado(), pago.monto()),
        (EstadoPago::PorRevisar, pen(28_000))
    );
    assert_eq!(pedido.pedido.estado().como_texto(), "abierto");
    assert!(a.memoria.comprobantes.lock().unwrap().contains_key(&pago.id()));
    let registrados = a.registrados.lock().unwrap();
    let enlace = Some(EnlacePagoId::desde(Uuid::from_u128(70)));
    assert_eq!(*registrados, [(Autor::sistema(), empresa(), enlace)]);
}

#[tokio::test]
async fn respeta_el_monto_que_la_persona_dice_haber_pagado() {
    let p = pagina().await;
    let c = CapturaDePagina {
        monto_centimos: Some(14_000),
        ..captura()
    };
    p.subir_captura(&codigo(), c).await.unwrap();
    let a = p.almacen();
    assert_eq!(a.memoria.pedido(a.pedido).pagos[0].monto(), pen(14_000));
}

#[tokio::test]
async fn lo_invalido_se_rechaza_antes_de_guardar_la_imagen() {
    // Seguridad: entradas no confiables de una ruta pública.
    let casos = [
        (
            CapturaDePagina {
                medio: "transferencia".into(),
                ..captura()
            },
            "medio",
        ),
        (
            CapturaDePagina {
                medio: "niubiz".into(),
                ..captura()
            },
            "medio",
        ),
        (
            CapturaDePagina {
                monto_centimos: Some(0),
                ..captura()
            },
            "monto",
        ),
        (
            CapturaDePagina {
                bytes: b"<script>".to_vec(),
                ..captura()
            },
            "captura",
        ),
    ];
    let p = pagina().await;
    for (c, esperado) in casos {
        match p.subir_captura(&codigo(), c).await {
            Err(ErrorServicioVentas::Dominio(ErrorVentas::Dato { campo, .. })) => assert_eq!(campo, esperado),
            otro => panic!("{esperado}: {otro:?}"),
        }
    }
    let negativo = CapturaDePagina {
        monto_centimos: Some(-1),
        ..captura()
    };
    assert!(p.subir_captura(&codigo(), negativo).await.is_err());
    assert_eq!(guardado(&p), (0, 0));
    assert!(p.capturas().descartadas.lock().unwrap().is_empty());
}

#[tokio::test]
async fn un_enlace_vencido_se_ve_pero_no_recibe_capturas() {
    let p = pagina_en(Some(EstadoEmpresa::Activa), |a| {
        a.vence_en = Some(ahora() - Duration::seconds(1))
    })
    .await;
    let v = p.ver(&codigo()).await.unwrap();
    assert_eq!(
        (v.estado, v.por_pagar_centimos, v.medios.len()),
        ("vencido", 0, 0)
    );
    assert_eq!(
        p.subir_captura(&codigo(), captura()).await,
        Err(ErrorVentas::dato("enlace", "ya venció").into())
    );
    assert_eq!(guardado(&p), (0, 0));
}

#[tokio::test]
async fn solo_hay_una_captura_en_revision_aunque_lleguen_dos_a_la_vez() {
    // Seguridad: quien tenga el enlace no puede llenar la bandeja de capturas.
    let en_revision = Err(ErrorVentas::dato("enlace", "ya tiene una captura en revisión").into());
    let p = pagina().await;
    p.subir_captura(&codigo(), captura()).await.unwrap();
    assert_eq!(p.subir_captura(&codigo(), captura()).await, en_revision);
    assert_eq!(guardado(&p), (1, 1));
    // El segundo leyó la página antes de que el primero guardara: lo frena el bloqueo del pedido y su imagen se descarta.
    let p = pagina_en(Some(EstadoEmpresa::Activa), |a| a.lectura_vieja = true).await;
    let mut otra = captura();
    otra.bytes.push(1);
    p.subir_captura(&codigo(), captura()).await.unwrap();
    assert_eq!(p.subir_captura(&codigo(), otra).await, en_revision);
    assert_eq!(guardado(&p), (1, 1));
    assert_eq!(p.capturas().descartadas.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn sin_monto_escrito_registra_lo_que_la_pagina_cobraba_y_no_lo_que_decia_el_enlace() {
    let p = pagina().await;
    let a = p.almacen();
    entra_un_pago(a, 14_000).await;
    assert_eq!(p.ver(&codigo()).await.unwrap().por_pagar_centimos, 14_000);
    p.subir_captura(&codigo(), captura()).await.unwrap();
    assert_eq!(a.memoria.pedido(a.pedido).pagos[1].monto(), pen(14_000));
}

#[tokio::test]
async fn si_el_pedido_se_paga_mientras_tanto_la_captura_no_entra() {
    // Quien leyó la página antes de que se aprobara el total no deja un pago de más.
    let p = pagina_en(Some(EstadoEmpresa::Activa), |a| a.lectura_vieja = true).await;
    entra_un_pago(p.almacen(), 28_000).await;
    assert_eq!(
        p.subir_captura(&codigo(), captura()).await,
        Err(ErrorVentas::dato("enlace", "ya está pagado").into())
    );
    assert_eq!(guardado(&p), (1, 0));
}

#[tokio::test]
async fn la_transferencia_muestra_solo_las_cuentas_de_la_moneda() {
    let cuenta = |moneda, numero| {
        CuentaBancaria::nueva("BCP", moneda, numero, Some("00219100123456701255"), "Renaser").unwrap()
    };
    let cuentas = vec![
        cuenta(Moneda::Pen, "1911234567"),
        cuenta(Moneda::Usd, "1917654321"),
    ];
    let cobros = DatosDeCobro::nuevos(None, cuentas, vec![MedioCobro::Transferencia]).unwrap();
    let p = pagina_con(Some(EstadoEmpresa::Activa), cobros, |_| {}).await;
    let v = p.ver(&codigo()).await.unwrap();
    assert_eq!(
        (v.medios.as_slice(), v.yape.is_none()),
        (["transferencia"].as_slice(), true)
    );
    let vistas: Vec<_> = v
        .cuentas
        .iter()
        .map(|c| (c.banco.as_str(), c.numero.as_str(), c.interbancario.as_deref()))
        .collect();
    assert_eq!(vistas, [("BCP", "1911234567", Some("00219100123456701255"))]);
}
