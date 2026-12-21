# Implementación local del plan 039

Ricardo autorizó en Plan-Rust-039.html extender la tabla de campañas y su API. El cambio sigue la constitución del repositorio. Se conservan los crates, los permisos, los límites de carga y el aislamiento por empresa de 035 y 037. El generador y la web quedan fuera de esta rama.

- R1 y R4. La migración 0005 agrega origen y formato, identifica los diseños históricos como generados ZIP y restringe las parejas válidas. Se mantiene la clave única por empresa, campaña y archivo, la política por fila y las concesiones de solo inserción y lectura. Guardar valida la revisión con la agenda de 035 y lee el tipo del original por el puerto de archivos. La escritura comprueba la ronda y la edición bajo el mismo candado que 037 y registra solo cambios efectivos.
- R2. El listado proyecta origen y formato. La descarga por campaña y producto verifica el tipo y permite en importaciones solo el original adjunto con aislamiento del navegador. El contrato HTTP se detalla en contrato.md y en OpenAPI.
- R3. El adaptador obtiene el origen del historial autorizado. Los diseños generados verifican su material como en 037. En los importados la huella archivada corresponde a la revisión al guardar. Recuperarlos reinicia la edición para volver a revisar contra el evento vigente y confirmar el mapeo. La referencia aprobada y su montaje se conservan.
- Pruebas locales de integridad, contrato, autorización, concurrencia y recorrido por HTTP en PostgreSQL con datos de prueba. Verificación completa y E2E a cargo del verificador después de revisión independiente.

Documentación oficial consultada en las versiones instaladas de [SQLx 0.9.1](https://docs.rs/sqlx/0.9.1/sqlx/query/struct.Query.html) y [Axum 0.8.9](https://docs.rs/axum/0.8.9/axum/response/trait.IntoResponse.html). Referencia de [ALTER TABLE en PostgreSQL 18](https://www.postgresql.org/docs/18/sql-altertable.html).
