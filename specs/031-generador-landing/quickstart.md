# Comprobación local

1. Usar el perfil del arnés y una base de prueba por carpeta. Antes de verificar, revisar la especificación, las rutas, las migraciones y los límites con otro modelo.
2. Ejercitar los rechazos sin sesión, sin permiso, con recurso ajeno, con permiso vencido y con archivos no públicos. Repetir con la protección desactivada solo en una copia local para comprobar que la prueba falla y restaurarla.
3. Ejecutar `scripts/verificar.sh --rapido` con el turno de `pesado.sh`. El verificador independiente corre `scripts/verificar.sh` y `scripts/e2e.sh` mediante el arnés y confirma sus códigos de salida.
4. Con servicios locales, crear la campaña con sus preguntas y un ponente autorizado. Generar, consultar, descargar y comprobar que se mantiene la página aprobada hasta una nueva aprobación. Verificar con Maestro el formulario sin consentimiento, el envío aceptado y la relectura sin duplicados.
5. Revisar las trazas y las capturas sin credenciales. Apagar los servicios del ensayo. Registrar los controles pendientes antes de entregar al dueño.

## Comprobaciones de la pieza

- `pesado.sh specs/031-generador-landing/probar.sh` coteja los escenarios del kit y del servidor, prueba el generador y usa una base efímera para campañas, seguridad por fila y contrato HTTP.
- `pesado.sh specs/031-generador-landing/probar-rechazo.sh` ejecuta la prueba de rutas permitidas en una copia de la revisión actual. Comprueba que la misma prueba falla si se permite al diseñador sustituir la base y elimina su propia copia.
- La salida de la prueba `generador_local_entrega_el_paquete_y_reserva_la_publicacion_al_equipo` incluye el conteo de viajes a PostgreSQL por operación. Antes de medir se detiene el trabajador para excluir sus consultas. Los GET se comprueban como lecturas con la misma excepción de identidad que en la spec 006.

Si el turno va a superar la vida de la terminal, `specs/031-generador-landing/turno.sh` lanza una sola tanda como servicio temporal de la cuenta. Usa el mismo `pesado.sh` y encadena la prueba de la pieza, arquitectura y verificación rápida. No ejecutar dos tandas a la vez. El script imprime el directorio del registro y del código de salida. El retorno inicial solo acredita el arranque del servicio. La evidencia es el valor de `salida` cuando finaliza. Si ese archivo falta, la ejecución queda sin acreditar.
