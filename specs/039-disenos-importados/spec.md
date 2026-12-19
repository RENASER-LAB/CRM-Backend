# 039 · Volver a usar páginas importadas

Ricardo aprobó el plan local Plan-Rust-039.html el 19 de diciembre de 2026. El equipo de Marketing quiere conservar bajo una misma campaña tanto los diseños generados como las páginas propias que decida guardar. Seleccionar archivos en la web no guarda diseños en el servidor.

## Escenarios y criterios

1. **[039-R1]** Puedo guardar con nombre el HTML pegado, un archivo HTML o un ZIP en edición después de su revisión vigente sin bloqueos. Si repito la operación con los mismos bytes, conservo la primera fila, nombre y autor. Una versión o edición desplazada se rechaza.
2. **[039-R2]** Al volver a abrir la ficha encuentro los diseños con su procedencia, formato e indicadores de edición y publicación. Puedo descargar el original importado idéntico como adjunto. La vista de terceros en el CRM y las conversiones de formato se rechazan.
3. **[039-R3]** Al recuperar un diseño importado solo cambia la edición y la versión. La página pública, su montaje y el historial permanecen. Aun si elijo la misma página necesito revisar de nuevo y confirmar las fechas vigentes al aprobar. Se conservan las verificaciones del material generado.
4. **[039-R4]** Los permisos de la 037 y la marca y empresa activas limitan cada operación a la campaña indicada. Los cambios efectivos dejan una auditoría sin textos ni formularios. Un identificador de otra campaña no da acceso a sus archivos.

## Prueba de salida

Probar los cuatro escenarios por HTTP en PostgreSQL 18 local, con reintentos y edición simultánea. Tras revisión independiente deben pasar scripts/verificar.sh y scripts/e2e.sh. El recorrido web de Maestro recupera desde otra sesión y compara la página pública. Sin conexión a proveedores, DNS, despliegue ni fusión.
