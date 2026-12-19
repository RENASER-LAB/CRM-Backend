# Integración de las piezas aprobadas

Rama local dedicada desde la revisión 033 sobre B3. Incorporar los cambios por función con cherry-pick. Conservar las pruebas, cuotas, comprobaciones de versión y permisos de cada entrega. Registrar diferencias de contrato entre piezas y volver al responsable de cada una si cambia el alcance. Sin migraciones ni dependencias distintas de las de los planes originales. El ensayo conjunto sigue sus controles y criterios de aceptación. No se modifica el diseño del CRM.

## Vista previa de una alternativa

La 037 compartía los bytes de la portada descargada y de la vista previa con estilos incrustados. La 038 separa esos estilos para el visitante. La consulta autenticada de diseños distingue ahora tres salidas fijas. El formato html conserva los bytes de index.html, zip conserva el paquete y vista usa la copia privada de la portada con estilos en línea. Para los archivos anteriores se conserva la portada histórica. No se añade una ruta pública. La descarga privada mantiene el alcance de la empresa y el aislamiento. La prueba de API compara las tres salidas.

## Recuperación tras editar el estilo

El paquete de cada alternativa conserva el aspecto que se guardó. Las reglas manuales de la campaña se aplican en la próxima generación. Al comparar la compatibilidad se separa solo la clave de presentación ajustes del contexto del generador. Permanecen la versión de edición, los permisos y todos los datos de la campaña, incluidos los precios, las fotos y las fechas. El ensayo verifica que un cambio de estilo no impida recuperar el archivo anterior.
