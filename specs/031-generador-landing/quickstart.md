# Comprobación local

1. Usar el perfil del arnés y una base de prueba por carpeta. Antes de verificar, revisar la especificación, las rutas, las migraciones y los límites con otro modelo.
2. Ejercitar los rechazos sin sesión, sin permiso, con recurso ajeno, con permiso vencido y con archivos no públicos. Repetir con la protección desactivada solo en una copia local para comprobar que la prueba falla y restaurarla.
3. Ejecutar `scripts/verificar.sh --rapido` con el turno de `pesado.sh`. El verificador independiente corre `scripts/verificar.sh` y `scripts/e2e.sh` mediante el arnés y confirma sus códigos de salida.
4. Con servicios locales, crear la campaña con sus preguntas y un ponente autorizado. Generar, consultar, descargar y comprobar que se mantiene la página aprobada hasta una nueva aprobación. Verificar con Maestro el formulario sin consentimiento, el envío aceptado y la relectura sin duplicados.
5. Revisar las trazas y las capturas sin credenciales. Apagar los servicios del ensayo. Registrar los controles pendientes antes de entregar al dueño.
