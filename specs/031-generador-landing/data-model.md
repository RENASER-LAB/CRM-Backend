# Datos de la generación

- `ia.ia_trabajos` mantiene la clave de idempotencia por empresa, datos de entrada, resultado, estado y arrendamiento. Se añade la clave externa compuesta a la campaña. La referencia a publicación pasa a admitir nulos y exactamente una de las dos referencias debe estar presente. Las migraciones de IA anteriores a campañas se mantienen intactas.
- `generador.auditoria` es la única tabla nueva. Los datos del ponente pertenecen a `anuncios.recursos`. Los tipos aceptados por archivos incluyen el paquete descargable. Cada módulo conserva sus claves y migraciones.
- `campanas.landings` distingue el archivo actual y el aprobado. Si la generación falla o la cancela el equipo, no debe sustituir al que sigue vigente.

## Recuperación

El identificador de repetición incluye la empresa, la campaña, la persona y la clave del cliente. La lectura admite también claves del primer ensayo si coinciden los tres datos de pertenencia. Reutilizar el mismo UUID desde otra cuenta no devuelve el trabajo de la persona anterior.

Cada pedido conserva la versión y el archivo de origen. La transacción que cambia el borrador incluye el identificador del trabajo en `campanas.auditoria`. Si el trabajador cae después de la entrega, al retomar consulta ese comprobante antes de intentar otra edición. De existir el comprobante, completa el estado de la cola y conserva cualquier edición posterior. Después de tres abandonos, la reserva siguiente solo permite esa conciliación. Si no existe comprobante, registra un fallo de tiempo.
