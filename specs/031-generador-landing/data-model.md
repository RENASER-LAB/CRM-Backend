# Datos de la generación

- `ia.ia_trabajos` mantiene la clave de idempotencia por empresa, datos de entrada, resultado, estado y arrendamiento. Se añade la clave externa compuesta a la campaña. La referencia a publicación pasa a admitir nulos y exactamente una de las dos referencias debe estar presente. Las migraciones de IA anteriores a campañas se mantienen intactas.
- `generador.auditoria` es la única tabla nueva. Los datos del ponente pertenecen a `anuncios.recursos`. Los tipos aceptados por archivos incluyen el paquete descargable. Cada módulo conserva sus claves y migraciones.
- `campanas.landings` distingue el archivo actual y el aprobado. Si la generación falla o la cancela el equipo, no debe sustituir al que sigue vigente.
