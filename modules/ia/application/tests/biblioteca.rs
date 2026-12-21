//! El caso de uso de la biblioteca con dobles de sus puertos: qué consulta llega al almacén, cómo se acota el límite y que
//! un error del almacén sube tal cual (spec 012, T7), y que solo busca con el rol activo del destinatario (spec 025, 025-R9).
#![allow(clippy::unwrap_used)]

use ia_api::{BibliotecaIa, FragmentoEncontrado};
use ia_application::{GuardarUsoFuente, LeerBiblioteca, RolesDeDocumentos, ServicioBiblioteca};
use ia_domain::{Consulta, LimiteBusqueda, MAX_CARACTERES_CONSULTA, MAX_FRAGMENTOS};
use kernel::{EmpresaId, ErrorAlmacen, MarcaId, RolId, UsuarioId};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Lo que recibió el doble de lectura en cada llamada.
type Llamada = (EmpresaId, RolId, Option<MarcaId>, String, u16);

/// Doble de lectura: anota cada llamada y devuelve lo que se le dio (o su error).
#[derive(Clone, Default)]
struct LeerDoble {
    llamadas: Arc<Mutex<Vec<Llamada>>>,
    respuesta: Arc<Mutex<Vec<FragmentoEncontrado>>>,
    falla: Arc<Mutex<Option<ErrorAlmacen>>>,
}

impl LeerBiblioteca for LeerDoble {
    async fn buscar(
        &self,
        empresa: EmpresaId,
        rol: RolId,
        marca: Option<MarcaId>,
        consulta: &Consulta,
        limite: LimiteBusqueda,
    ) -> Result<Vec<FragmentoEncontrado>, ErrorAlmacen> {
        self.llamadas.lock().unwrap().push((
            empresa,
            rol,
            marca,
            consulta.como_texto().to_owned(),
            limite.valor(),
        ));
        if let Some(e) = self.falla.lock().unwrap().clone() {
            return Err(e);
        }
        Ok(self.respuesta.lock().unwrap().clone())
    }
}

/// Doble de escritura: anota qué fuentes marcó cada marca.
#[derive(Clone, Default)]
struct GuardarDoble {
    marcados: Arc<Mutex<Vec<(EmpresaId, MarcaId, Uuid)>>>,
}

impl GuardarUsoFuente for GuardarDoble {
    async fn marcar_usada(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        documento: Uuid,
    ) -> Result<(), ErrorAlmacen> {
        self.marcados.lock().unwrap().push((empresa, marca, documento));
        Ok(())
    }
}

/// El rol de quien recibe: solo [`ROSA`] tiene uno ([`ROL`]); cualquier otra persona no es de la empresa.
#[derive(Clone, Default)]
struct RolesDoble;

const ROSA: UsuarioId = UsuarioId::desde(Uuid::from_u128(0x505a));
const ROL: RolId = RolId::desde(Uuid::from_u128(0x201));

impl RolesDeDocumentos for RolesDoble {
    async fn ids_de_roles(&self, _empresa: EmpresaId) -> Result<Vec<RolId>, ErrorAlmacen> {
        Ok(vec![ROL])
    }

    async fn rol_activo(
        &self,
        _empresa: EmpresaId,
        usuario: UsuarioId,
    ) -> Result<Option<RolId>, ErrorAlmacen> {
        Ok((usuario == ROSA).then_some(ROL))
    }
}

fn empresa() -> EmpresaId {
    EmpresaId::desde(Uuid::from_u128(1))
}

fn fragmento(n: i32) -> FragmentoEncontrado {
    FragmentoEncontrado {
        documento: Uuid::from_u128(7),
        orden: n,
        titulo: "Clase de delegación".into(),
        texto: format!("fragmento {n}"),
    }
}

fn servicio() -> (
    ServicioBiblioteca<LeerDoble, GuardarDoble, RolesDoble>,
    LeerDoble,
    GuardarDoble,
) {
    let (leer, guardar) = (LeerDoble::default(), GuardarDoble::default());
    (
        ServicioBiblioteca::nuevo(leer.clone(), guardar.clone(), RolesDoble),
        leer,
        guardar,
    )
}

#[tokio::test]
async fn una_consulta_valida_llega_limpia_al_almacen_con_su_marca() {
    let (s, leer, _) = servicio();
    *leer.respuesta.lock().unwrap() = vec![fragmento(0), fragmento(1)];
    let marca = Some(MarcaId::desde(Uuid::from_u128(9)));
    let r = s
        .buscar(empresa(), ROSA, marca, "  delegar\ttareas ", 5)
        .await
        .unwrap();
    assert_eq!(
        r,
        vec![fragmento(0), fragmento(1)],
        "se conserva el orden del almacén"
    );
    assert_eq!(
        *leer.llamadas.lock().unwrap(),
        vec![(empresa(), ROL, marca, "delegar tareas".to_owned(), 5)]
    );
}

#[tokio::test]
async fn una_consulta_vacia_o_corta_no_devuelve_nada_ni_toca_el_almacen() {
    let (s, leer, _) = servicio();
    *leer.respuesta.lock().unwrap() = vec![fragmento(0)];
    for consulta in ["", "   ", "ab", "?! ?!", " a b "] {
        let r = s.buscar(empresa(), ROSA, None, consulta, 5).await.unwrap();
        assert!(r.is_empty(), "«{consulta}» devolvió algo");
    }
    assert!(
        leer.llamadas.lock().unwrap().is_empty(),
        "no debió llegar al almacén"
    );
}

#[tokio::test]
async fn el_limite_se_acota_antes_de_pedir_y_la_lista_se_corta_si_el_adaptador_se_pasa() {
    let (s, leer, _) = servicio();
    *leer.respuesta.lock().unwrap() = (0..50).map(fragmento).collect();
    let r = s
        .buscar(empresa(), ROSA, None, "delegación", u16::MAX)
        .await
        .unwrap();
    assert_eq!(r.len(), usize::from(MAX_FRAGMENTOS), "se corta al tope");
    let r0 = s.buscar(empresa(), ROSA, None, "delegación", 0).await.unwrap();
    assert_eq!(r0.len(), 1, "el límite 0 pasa a 1");
    let pedidos: Vec<u16> = leer.llamadas.lock().unwrap().iter().map(|l| l.4).collect();
    assert_eq!(pedidos, vec![MAX_FRAGMENTOS, 1]);
}

#[tokio::test]
async fn una_consulta_larga_se_recorta_antes_de_buscar() {
    let (s, leer, _) = servicio();
    s.buscar(empresa(), ROSA, None, &"palabra ".repeat(200), 3)
        .await
        .unwrap();
    let enviada = leer.llamadas.lock().unwrap()[0].3.clone();
    assert_eq!(enviada.chars().count(), MAX_CARACTERES_CONSULTA);
}

#[tokio::test]
async fn el_error_del_almacen_sube_tal_cual() {
    let (s, leer, _) = servicio();
    *leer.falla.lock().unwrap() = Some(ErrorAlmacen::NoDisponible);
    let e = s
        .buscar(empresa(), ROSA, None, "delegación", 3)
        .await
        .unwrap_err();
    assert_eq!(e, ErrorAlmacen::NoDisponible);
}

#[tokio::test]
async fn marcar_usado_pasa_la_marca_y_la_fuente_al_puerto_de_escritura() {
    let (s, _, guardar) = servicio();
    let (doc, marca) = (Uuid::from_u128(7), MarcaId::desde(Uuid::from_u128(9)));
    s.marcar_usado(empresa(), marca, doc).await.unwrap();
    assert_eq!(*guardar.marcados.lock().unwrap(), vec![(empresa(), marca, doc)]);
}

#[tokio::test]
async fn sin_rol_activo_en_la_empresa_no_se_busca_nada() {
    // Aceptación: 025-R9
    // Seguridad: quien no tiene rol en la empresa (o su membresía está suspendida) no recibe ningún documento, y la búsqueda ni
    // llega al almacén.
    let (s, leer, _) = servicio();
    *leer.respuesta.lock().unwrap() = vec![fragmento(0)];
    let otra = UsuarioId::desde(Uuid::from_u128(0xbad));
    let r = s.buscar(empresa(), otra, None, "delegación", 5).await.unwrap();
    assert!(r.is_empty());
    assert!(leer.llamadas.lock().unwrap().is_empty());
}
