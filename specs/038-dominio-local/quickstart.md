# Guía de verificación local

1. Preparar dos empresas, sus marcas y campañas de prueba con PostgreSQL 18 desechable. Configurar dos nombres bajo `.localhost` en bucle local. Comprobar raíz y subruta de un dominio, la misma subruta de la otra empresa y una ruta ambigua.
2. Antes de publicar comprobar 404, abrir la portada con enlace firmado y verificar el paso 6. Ensayar la cookie de activos con otra empresa, dominio, campaña, archivo y plazo vencido. Intentar el acceso a la API privada, cabeceras reenviadas y archivos internos.
3. Publicar, enviar el registro parcial y final, repetir el envío y comparar la huella de portada por código y por dominio. Editar, aprobar y comprobar que solo la aprobación cambia el archivo servido.
4. Ejecutar las pruebas focalizadas y `scripts/verificar.sh --rapido` con `pesado.sh`. Demostrar los rechazos con fallos temporales acotados y revertidos en la copia local. Anotar comandos, códigos de salida y ubicaciones.
5. Tras revisión independiente, el verificador ejecuta `scripts/verificar.sh` y `scripts/e2e.sh` con el mismo turno. La integración con sitio-038 aporta Maestro, capturas de 390 y 1440 px y la prueba sin JavaScript. Revisar los registros antes de entregar.
