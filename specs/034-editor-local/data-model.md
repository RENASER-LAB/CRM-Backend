# Datos y concurrencia

| Dueño | Datos | Regla |
| --- | --- | --- |
| Campañas | `landings.ajustes`, `campanas.version` | Leer el valor nulo como tema y reglas vacíos. Reemplazar el objeto entero tras validar, controlar la versión y auditar en la misma transacción. Una edición concurrente devuelve conflicto. |
| Campañas | Preguntas, opciones y umbral | Copiar solo las activas con identificadores nuevos en el destino. Reutilizar el guardado y retiro de preguntas con respuestas. Mantener el consentimiento del destino. |
| IA | `ia_trabajos` | Un trabajo de imagen por pedido, clave diferenciada por tipo, campaña, solicitante y clave del cliente dentro de la empresa. Guardar selección y ponente en la entrada. En el resultado conservar los identificadores privados de los archivos generados. |
| Archivos | Imágenes de prueba | Guardar por empresa. No exponer un archivo por conocer su identificador. |
| Anuncios | `recursos` | Tras aprobación, crear una foto de la marca con `padre_id` del ponente, `archivo_id` de la propuesta y permiso. Verificar también al seleccionar que el permiso del padre permanezca vigente. |
| Generador | `generador.auditoria` | Registrar la operación, empresa, solicitante o aprobador y trabajo. La auditoría de anuncios identifica también el recurso y el archivo aprobado. Omitir texto libre, datos personales, imágenes y secretos. |

**Migración aprobada para el ensayo local.** En `modules/ia/outbound/migrations/0007_imagen_campana.sql`, cambiar solo `ia_trabajos_destino` para permitir en campañas texto o imagen. Conservar el solicitante obligatorio, la ausencia de número de lámina, la exclusión con publicaciones y la referencia compuesta. Ensayar la actualización desde 0006 con trabajos existentes. No requiere migración de campañas ni de anuncios.

**Aprobación concurrente.** Validar el trabajo terminado, su empresa, campaña, tipo, ponente y archivo. En anuncios bloquear el ponente, verificar vigencia y marca, releer la foto vinculada y devolver el mismo recurso si ya existe. Auditar el alta junto con el recurso en anuncios. Registrar la acción en generador según 024 §14. Probar el reintento si se interrumpe entre ambos módulos, sin cambiar la identidad de quien aprobó primero.

**Compatibilidad.** Mantener la lectura de trabajos de texto previos y las claves ya asignadas. Una imagen sigue las reservas y cancelaciones de la cola de campañas, sin llegar a la entrega de paquetes de página. La cola de publicaciones sigue exigiendo `publicacion_id`. Solo un resultado terminado y vigente permite aprobar.
