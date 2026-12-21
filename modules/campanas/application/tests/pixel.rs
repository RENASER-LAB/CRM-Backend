//! Autorización y comprobación automática del Pixel sin depender del tiempo de la red.
#![allow(clippy::unwrap_used)]
use campanas_application::{
    ActualizarPixel, ConsultaEmpresa, ErrorDeCampanas, EstadoEmpresa, GuardarComprobacionPixel,
    LeerMarcasVisibles, LeerProductos, MedicionPixel, PaginaPixel, ResultadoPixel, ServicioPixel,
};
use kernel::{
    Actor, CampanaId, EmpresaId, ErrorAlmacen, MarcaId, MarcasVisibles, Membresia, Permiso, UsuarioId,
};
use std::{sync::Mutex, time::Duration};
use uuid::Uuid;

const EMPRESA: EmpresaId = EmpresaId::desde(Uuid::from_u128(1));
const CAMPANA: CampanaId = CampanaId::desde(Uuid::from_u128(2));
const MARCA: MarcaId = MarcaId::desde(Uuid::from_u128(3));

struct Empresa(EstadoEmpresa);

impl ConsultaEmpresa for Empresa {
    /// Simula el estado que se consulta al principio de cada recorrido.
    async fn estado(&self, _: EmpresaId) -> Result<Option<EstadoEmpresa>, ErrorAlmacen> {
        Ok(Some(self.0))
    }
}

struct Equipo(bool);
impl LeerMarcasVisibles for Equipo {
    /// Permite ocultar el producto para aislar el control por marca.
    async fn marcas_visibles(&self, _: EmpresaId, _: UsuarioId) -> Result<MarcasVisibles, ErrorAlmacen> {
        Ok(if self.0 {
            MarcasVisibles::Todas
        } else {
            MarcasVisibles::Solo(Vec::new())
        })
    }
}

struct Productos;
impl LeerProductos for Productos {
    /// La prueba del Pixel no necesita sesiones.
    async fn agendas(
        &self,
        _: EmpresaId,
        _: &[Uuid],
    ) -> Result<campanas_application::systeme::Agendas, ErrorAlmacen> {
        Ok(Default::default())
    }

    /// Asocia la campaña de ensayo a una única marca.
    async fn marcas_de(
        &self,
        _: EmpresaId,
        productos: &[Uuid],
    ) -> Result<Vec<(Uuid, MarcaId)>, ErrorAlmacen> {
        Ok(vec![(productos[0], MARCA)])
    }
}

#[derive(Default)]
struct Paginas(Mutex<Vec<CampanaId>>);
impl GuardarComprobacionPixel for Paginas {
    /// Devuelve la campaña de prueba una sola vez por recorrido.
    async fn aprobadas(
        &self,
        empresa: EmpresaId,
        una: Option<CampanaId>,
        despues: Option<CampanaId>,
    ) -> Result<Vec<PaginaPixel>, ErrorAlmacen> {
        if despues.is_some() || una.is_some_and(|id| id != CAMPANA) {
            return Ok(Vec::new());
        }
        Ok(vec![PaginaPixel {
            empresa,
            campana: CAMPANA,
            producto: Uuid::from_u128(4),
            cuenta: Uuid::from_u128(5),
            pixel: None,
            version: 1,
            aprobada: time::OffsetDateTime::UNIX_EPOCH,
            entradas: vec!["Etapa_Taller_Entro".into()],
        }])
    }
    /// Cuenta las solicitudes de comprobación recibidas tras leer el Pixel.
    async fn comprobar(&self, pagina: &PaginaPixel) -> Result<(), ErrorAlmacen> {
        self.0.lock().unwrap().push(pagina.campana);
        Ok(())
    }
}

struct Anuncios {
    entro: bool,
    esperas: Mutex<Vec<Duration>>,
}
impl MedicionPixel for Anuncios {
    /// Registra la espera indicada al puerto de anuncios sin dormir ni llamar a ningún servicio.
    async fn medir(
        &self,
        pagina: &PaginaPixel,
        marca_producto: MarcaId,
        espera: Duration,
    ) -> Result<ResultadoPixel, ErrorAlmacen> {
        assert_eq!(marca_producto, MARCA);
        assert_eq!(pagina.entradas, ["Etapa_Taller_Entro"]);
        self.esperas.lock().unwrap().push(espera);
        Ok(ResultadoPixel {
            estado: "actualizado",
            comprobado: self.entro,
        })
    }
}

/// Un actor con autorización explícita para ambas lecturas.
fn actor() -> Actor {
    Actor {
        usuario: Some(UsuarioId::desde(Uuid::from_u128(6))),
        admin_plataforma: false,
        membresias: vec![Membresia {
            empresa: EMPRESA,
            rol: "Equipo".into(),
            permisos: vec![Permiso::AnunciosVer, Permiso::CampanasVer],
            marcas: None,
            activa: true,
        }],
    }
}

/// Monta el servicio sobre los dobles compartidos por ambos caminos.
fn servicio() -> ServicioPixel<Paginas, Anuncios, Empresa, Equipo, Productos> {
    ServicioPixel {
        paginas: Paginas::default(),
        anuncios: Anuncios {
            entro: true,
            esperas: Mutex::default(),
        },
        empresas: Empresa(EstadoEmpresa::Activa),
        marcas: Equipo(true),
        productos: Productos,
    }
}

/// La suspensión, la marca oculta y cada permiso faltante impiden la salida al proveedor.
#[tokio::test]
async fn acceso_antes_de_leer() {
    // Seguridad: los permisos de campaña y de anuncios se exigen antes de consultar el Pixel.
    let mut s = servicio();
    for i in [0, 1] {
        let mut actor = actor();
        actor.membresias[0].permisos.remove(i);
        assert!(matches!(
            s.manual(&actor, EMPRESA, CAMPANA).await,
            Err(ErrorDeCampanas::SinPermiso)
        ));
    }
    s.marcas = Equipo(false);
    assert!(matches!(
        s.manual(&actor(), EMPRESA, CAMPANA).await,
        Err(ErrorDeCampanas::NoExiste)
    ));
    s.empresas = Empresa(EstadoEmpresa::Suspendida);
    s.periodica(EMPRESA, Duration::from_secs(1800)).await.unwrap();
    assert!(s.anuncios.esperas.lock().unwrap().is_empty());
}

/// La acción manual y la tarea periódica comprueban solo cuando hay entrada posterior.
#[tokio::test]
async fn cada_lectura_aplica_su_espera_y_la_misma_comprobacion() {
    // Aceptación: 024-A32 024-A73
    let mut s = servicio();
    s.periodica(EMPRESA, Duration::from_secs(1800)).await.unwrap();
    assert_eq!(*s.paginas.0.lock().unwrap(), [CAMPANA]);
    assert!(s.manual(&actor(), EMPRESA, CAMPANA).await.unwrap().comprobado);
    s.anuncios.entro = false;
    s.periodica(EMPRESA, Duration::from_secs(300)).await.unwrap();
    assert_eq!(*s.paginas.0.lock().unwrap(), [CAMPANA, CAMPANA]);
    assert_eq!(
        *s.anuncios.esperas.lock().unwrap(),
        [900, 60, 150].map(Duration::from_secs)
    );
}
