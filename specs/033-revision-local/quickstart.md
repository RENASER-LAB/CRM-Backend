# Comprobación prevista

1. En la rama de la pieza ejecutar `scripts/aceptacion.sh`, `scripts/aceptacion.sh --seguridad` y `~/.config/renaser-e2e/herramientas/pesado.sh cargo test --locked -p generador-domain -p generador-application -p generador-outbound`. El doble HTTP ensaya la forma del [contrato](contrato.md) con un cuestionario de dos pasos. Los ejemplos mínimos se contrastan con el servicio real de 036. Invertir cada protección en copia de ensayo y comprobar su fallo antes de restaurar.
2. Ejecutar `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh --rapido`. Para integración con PostgreSQL 18 desechable, ejecutar `~/.config/renaser-e2e/herramientas/pesado.sh specs/033-revision-local/probar.sh`. En el cierre conjunto seguir también la guía de [031](../031-generador-landing/quickstart.md).
3. Tras revisión independiente, el verificador ejecuta `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh` y luego `~/.config/renaser-e2e/herramientas/pesado.sh scripts/e2e.sh` con el servicio local de 036. Ambos deben salir en cero. El navegador real debe confirmar las dos vistas, el formulario y la comparación con el original. Registrar qué se comprobó con simuladores.
4. Revisar trazas, captura y diferencias con el dueño. Sin evidencia de ambas vistas y aprobación visual, la paridad queda pendiente.

## Comparación por tramo de portada

El comparador recibe las respuestas JSON de 036 para el original y la página. La variable UMBRAL representa el umbral técnico configurado para el ensayo. Si falta, el comparador no puede certificar la paridad.

```bash
~/.config/renaser-e2e/herramientas/pesado.sh cargo run --locked -p generador-outbound --example paridad -- target/original.json target/pagina.json "${UMBRAL:?}"
```

Conservar la salida JSON por tramo y el código de salida. Se comparan los píxeles completos de 390 × 844 y 1440 × 900 y cada tramo posterior hasta el final de la portada. El último puede ser más corto. Una altura diferente, avisos, un tramo ausente o cualquier píxel distinto producen salida de error aunque la diferencia quede por debajo del umbral. Repetir la captura de los estados del kit y de cada página a comparar. Para ello, usar la página seleccionada como portada de la prueba en 036. No aplicar máscaras globales ni modificar las imágenes para tapar diferencias.

Dos cambios de la [031](../031-generador-landing/pedido-de-cambios.md) requieren registro separado. La entrada única afecta la presentación de las opciones y los destinos de registro. El consentimiento obligatorio y desmarcado en el primer paso puede cambiar el alto del formulario y la posición del botón. Guardar por separado las capturas y la decisión fechada en cada caso. La decisión del 18 de diciembre sobre el ejemplo de 031 no justifica otros cambios de fuente, espaciado, color ni contenido.
