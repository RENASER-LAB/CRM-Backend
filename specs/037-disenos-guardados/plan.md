# 037 · Guardar alternativas de la landing del CRM

Aprobado en local. La rama de ensayo sale de 27789ce, coordinada con 033, 034 y 035. Se respetan los permisos, controles de revisión y diseño de la [024](../024-campanas-landings-leads/spec.md), con la excepción X1 aprobada en este plan.

## Datos y operaciones

- Campañas mantiene la relación en `campanas.landing_disenos`. Una fila inmutable por empresa, campaña y archivo guardado. Identificador UUID, nombre, autor, hora y huella de compatibilidad. Claves foráneas de empresa, archivo y campaña, seguridad por fila obligatoria. El rol de la aplicación solo requiere lectura e inserción. La aprobación y la edición se siguen leyendo de la landing. No se copian binarios ni se cambia la tabla de archivos.
- El cliente usa las rutas de la empresa y campaña activas bajo `landing/disenos`. La lectura entrega los diseños, la versión de campaña y la referencia de edición observada. Guardar comprueba ambas dentro de la transacción. Elegir una edición toma un identificador de diseño de la propia campaña, verifica el contexto, conserva la aprobación y registra el cambio. Las dos escrituras requieren permiso de generación. Una edición obsoleta devuelve 409.
- Las descargas reutilizan el lector de archivos y la extracción de ZIP de la 031 para vista previa, HTML de portada y ZIP. El servidor resuelve el archivo desde el diseño autorizado. Usar un diseño no permite restaurar mediciones antiguas ni omitir controles de revisión.
- Actualizar OpenAPI, presupuestos de consultas y ensayos de la API. Solo se usan las dependencias vigentes. Guías de referencia de [SQLx](https://docs.rs/sqlx/), [Axum](https://docs.rs/axum/) y [PostgreSQL 18](https://www.postgresql.org/docs/18/ddl-rowsecurity.html).

La verificación y las pruebas de extremo a extremo pasan por el arnés. Se comparan además bytes descargados y publicados, los registros de auditoría y las vistas del estudio.
