# Diseños guardados bajo un mismo título

Ricardo aprobó el 19 de diciembre de 2026 el plan y diseño local Plan-Rust-037.html. El CRM genera páginas directamente. Importar HTML de otra aplicación es opcional. Se amplía **024-R12 y X1** con una sola tabla en campañas para los diseños guardados, conservando las referencias actuales a la edición y a la última aprobación. La sesión anterior solo contemplaba dos posiciones.

## Criterios de aceptación

1. **[037-R1]** Al guardar el diseño generado con un nombre, la campaña conserva el paquete completo por referencia, nombre, fecha, autor y datos de compatibilidad. La operación confirma el archivo que se vio. La misma versión no se duplica aunque se envíe dos veces. Una edición simultánea no guarda un diseño equivocado.
2. **[037-R2]** Bajo el título de la campaña se consultan los diseños recientes y anteriores, con su estado de edición y publicación. Recargar la pantalla o generar un diseño nuevo no elimina los guardados. Campañas distintas con títulos iguales quedan separadas.
3. **[037-R3]** Se puede ver la portada aislada y descargar HTML y ZIP de un diseño guardado. La vista previa no permite efectuar envíos ni cargar orígenes ajenos. Las fuentes privadas del paquete nunca se sirven al público.
4. **[037-R4]** Usar un diseño compatible vuelve a colocarlo en edición sin cambiar el archivo publicado. La operación comprueba la versión vista, los datos actuales y los permisos. Si los datos están desactualizados se informa del conflicto. La nueva edición se revisa antes de aprobar. La operación conserva el resto de diseños.
5. **[037-R5]** La API valida la empresa, marca, campaña y permisos de lectura o generación en cada ruta. Nunca se selecciona un diseño por el texto de su título ni por un archivo arbitrario. Los cambios se auditan sin registrar datos de los formularios.

## Prueba de salida

Con PostgreSQL 18 de ensayo se comprueban guardados concurrentes, rechazos, permisos y descargas por HTTP. La API y la web deben pasar sus verificaciones completas y recorridos E2E en local. Maestro guardará tres diseños desde el generador nativo, recargará el estudio y recuperará uno anterior. Se comparará la página pública antes y después. Se revisarán las capturas y los registros. Sin fusión ni envío a proveedores.
