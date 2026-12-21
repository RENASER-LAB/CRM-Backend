//! Ejecuta el mismo doble local de páginas que las pruebas HTTP del generador.
#[path = "../tests/comun/render.rs"]
mod render;

/// Informa al E2E del puerto elegido por el sistema y mantiene activo el servidor hasta la limpieza.
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("{}", render::direccion().await?);
    std::future::pending().await
}
