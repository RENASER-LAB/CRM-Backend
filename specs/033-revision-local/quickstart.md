# Comprobación prevista

1. En la rama de la pieza ejecutar `scripts/aceptacion.sh`, `scripts/aceptacion.sh --seguridad` y `~/.config/renaser-e2e/herramientas/pesado.sh cargo test --locked -p generador-domain -p generador-application -p generador-outbound`. La prueba de navegador simulado recibe los dos ejemplos del [contrato](contrato.md). Invertir cada protección en copia de ensayo y comprobar su fallo antes de restaurar.
2. Ejecutar `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh --rapido`. Para integración con PostgreSQL 18 desechable se sigue la guía de [031](../031-generador-landing/quickstart.md).
3. Tras revisión independiente, el verificador ejecuta `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh` y luego `~/.config/renaser-e2e/herramientas/pesado.sh scripts/e2e.sh` con el servicio local de 036. Ambos deben salir en cero. El navegador real debe confirmar las dos vistas, el formulario y la comparación con el original. Registrar qué se comprobó con simuladores.
4. Revisar trazas, captura y diferencias con el dueño. Sin evidencia de ambas vistas y aprobación visual, la paridad queda pendiente.
