//! La respuesta tardía de un proveedor no debe afectar al lote que retomó otro trabajador (issue #74).
#![allow(clippy::unwrap_used)]

mod comun;
#[path = "../../tests/apoyo/vectores.rs"]
mod vectores;

use comun::{empresa, pool_migrado};
use ia_application::{ColaDeEmbeddings, GuardarDocumento, LeerDocumentos, LotePendiente, ResultadoSubida};
use ia_domain::{DatosDocumento, EstadoDocumento, MotivoFalloDocumento, NuevoDocumento, RolesDocumento};
use ia_outbound::DocumentosPg;
use kernel::Autor;
use time::{Duration, OffsetDateTime};
use vectores::vector_de;

/// Busca el documento de esta prueba aunque la cola global conserve pendientes de otras pruebas.
async fn tomar(d: &DocumentosPg, id: ia_domain::DocumentoId, ahora: OffsetDateTime) -> LotePendiente {
    for _ in 0..200 {
        let lote = d
            .tomar(ahora, ahora + Duration::minutes(2), 1)
            .await
            .unwrap()
            .unwrap();
        if lote.documento == id {
            return lote;
        }
    }
    unreachable!("el documento no apareció en la cola")
}

#[tokio::test]
async fn una_respuesta_tardia_no_pisa_el_arriendo_del_siguiente_trabajador() {
    // Aceptación: 025-R3
    // Aceptación: 025-R4
    let Some(pool) = pool_migrado().await else { return };
    let e = empresa(&pool).await;
    let d = DocumentosPg::nuevo(pool);
    let doc = NuevoDocumento::validar(DatosDocumento {
        titulo: "Prueba de arriendo".into(),
        origen: "arriendo".into(),
        texto: "Delegar tareas en el equipo. ".repeat(80),
        marca: None,
        tema: None,
    })
    .unwrap();
    let subida = d
        .subir(e, &doc, &RolesDocumento::default(), &Autor::sistema())
        .await
        .unwrap();
    let ResultadoSubida::Creado(id) = subida else {
        unreachable!("la empresa es nueva")
    };
    // Incluso si nadie lo retomó aún, el almacén rechaza el resultado de una toma vencida.
    let ahora = OffsetDateTime::now_utc();
    let vencido = tomar(&d, id, ahora - Duration::minutes(5)).await;
    let pares = [(0, vector_de(&vencido.fragmentos[0].1))];
    assert_eq!(
        d.guardar_vectores(e, id, vencido.arriendo, "anterior", &pares)
            .await
            .unwrap(),
        None
    );
    assert!(
        !d.registrar_fallo(e, id, vencido.arriendo, MotivoFalloDocumento::Tiempo, ahora, 5)
            .await
            .unwrap()
    );

    let primero = tomar(&d, id, ahora).await;
    let despues = ahora + Duration::minutes(3);
    let segundo = tomar(&d, id, despues).await;
    assert_eq!(primero.fragmentos, segundo.fragmentos);
    assert_ne!(primero.arriendo.version, segundo.arriendo.version);

    // Un éxito atrasado y un fallo viejo llegan después de que otro trabajador retoma la misma fila.
    let guardado = d
        .guardar_vectores(e, id, primero.arriendo, "anterior", &pares)
        .await
        .unwrap();
    let fallo = d
        .registrar_fallo(e, id, primero.arriendo, MotivoFalloDocumento::Tiempo, despues, 5)
        .await
        .unwrap();
    let visto = d.ver(e, id).await.unwrap().unwrap();
    assert_eq!(
        (visto.con_vector, visto.intentos),
        (0, 0),
        "un resultado atrasado modificó el nuevo lote"
    );
    assert_eq!((guardado, fallo), (None, false));
    assert_eq!(visto.estado, EstadoDocumento::Procesando);
    assert_eq!(
        d.guardar_vectores(e, id, segundo.arriendo, "vigente", &pares)
            .await
            .unwrap(),
        Some(false)
    );
    assert_eq!(d.ver(e, id).await.unwrap().unwrap().con_vector, 1);

    // Archivar y reactivar invalida la respuesta anterior aunque ambas tomas venzan en el mismo instante.
    let previo = tomar(&d, id, despues).await;
    for (antes, siguiente, accion) in [
        (
            EstadoDocumento::Procesando,
            EstadoDocumento::Archivado,
            "archivar",
        ),
        (
            EstadoDocumento::Archivado,
            EstadoDocumento::Procesando,
            "reactivar",
        ),
    ] {
        assert!(
            d.cambiar_estado(e, id, antes, siguiente, accion, &Autor::sistema())
                .await
                .unwrap()
        );
    }
    let vigente = tomar(&d, id, despues).await;
    assert_eq!(previo.arriendo.vence, vigente.arriendo.vence);
    assert_ne!(previo.arriendo.version, vigente.arriendo.version);
    let (orden, texto) = &vigente.fragmentos[0];
    let pares = [(*orden, vector_de(texto))];
    assert_eq!(
        d.guardar_vectores(e, id, previo.arriendo, "anterior", &pares)
            .await
            .unwrap(),
        None
    );
    assert!(
        !d.registrar_fallo(e, id, previo.arriendo, MotivoFalloDocumento::Tiempo, despues, 5)
            .await
            .unwrap()
    );
    let visto = d.ver(e, id).await.unwrap().unwrap();
    assert_eq!((visto.con_vector, visto.intentos), (1, 0));
    assert!(
        d.guardar_vectores(e, id, vigente.arriendo, "vigente", &pares)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(d.ver(e, id).await.unwrap().unwrap().con_vector, 2);
}
