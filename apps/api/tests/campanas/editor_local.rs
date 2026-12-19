//! Escenarios del editor que comparten el entorno privado de la campaña generada en 031.
use super::*;

/// Comprueba que las reglas viven en la campaña aunque dos personas editen el mismo borrador.
pub(super) async fn ajustar(app: &Router, e: &Equipo, ajeno: &str, c: &str) {
    let ruta = format!("{c}/ajustes");
    let (s, ficha, _) = pedir_como(app, Some(&e.marketing), Method::GET, &ruta, None).await;
    assert_eq!(s, StatusCode::OK, "{ficha}");
    assert_eq!(ficha["ajustes"]["reglas"], json!([]));
    let mut pedido = json!({"version":ficha["version"],"ajustes":{
        "version":1,"tema":{"--rn-acento":"#abcdef"},"reglas":[
        {"id":"titulo","selector":"h1","pagina":"landing","dispositivo":"celular","propiedades":{"font-size":"42px"}}]}});
    for (cuenta, estado) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(ajeno), StatusCode::NOT_FOUND),
        (Some(e.marketing.as_str()), StatusCode::FORBIDDEN),
    ] {
        let (s, _, _) = pedir_como(app, cuenta, Method::PUT, &ruta, Some(pedido.clone())).await;
        assert_eq!(s, estado);
    }
    let guardar = |p| pedir_como(app, Some(&e.admin), Method::PUT, &ruta, Some(p));
    let (a, b) = tokio::join!(guardar(pedido.clone()), guardar(pedido.clone()));
    let mut estados = [a.0.as_u16(), b.0.as_u16()];
    estados.sort();
    assert_eq!(estados, [200, 409], "{}, {}", a.1, b.1);
    let (_, vista, _) = pedir_como(app, Some(&e.admin), Method::GET, &ruta, None).await;
    assert_eq!(vista["ajustes"], pedido["ajustes"]);
    pedido["version"] = vista["version"].clone();
    pedido["ajustes"]["tema"]["--rn-acento"] = json!("url(https://example.test)");
    assert_eq!(guardar(pedido).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        pedir_como(app, Some(&e.admin), Method::GET, &ruta, None).await.1,
        vista
    );
}
