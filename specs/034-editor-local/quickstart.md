# Cómo verificar la 034 tras la aprobación

Usar el worktree de la pieza, una base desechable de PostgreSQL 18, Keycloak y cuentas de prueba locales. Los guiones preparan los servicios. Activar solo los simuladores del ensayo. Coordinar el turno de la máquina antes de compilar.

1. En cada cambio ejecutar `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh --rapido`. Exigir cobertura en `scripts/aceptacion.sh` de 034-R1 a R8 y marcas de seguridad en `scripts/aceptacion.sh --seguridad`.
2. En R1 a R3 comparar las páginas a 390 y 1440 px antes de guardar, tras regenerar y al retirar un ajuste. Comparar además 899 y 900 px, y el archivo público antes y después de aprobar. Enviar dos versiones iguales simultáneamente. Comprobar un éxito y un conflicto.
3. En R4 y R5 proponer con y sin filtro, intentar una salida inválida, copiar desde otra campaña accesible y una ajena y cotejar respuestas históricas y consentimiento.
4. En R6 a R8 pedir una, tres y cuatro fotos. Revocar el permiso durante la espera. Aprobar el mismo archivo dos veces en paralelo y verificar un solo recurso. Intentar aprobar la foto de otro pedido. Revisar que el paquete excluya las pendientes y que el trabajo antiguo de página siga funcionando tras la migración.
5. Para cada prueba de seguridad, retirar temporalmente la protección en local, observar el fallo esperado, restaurar y repetir. Conservar comando, código de salida y ubicación sin datos sensibles. Medir consultas por ruta en `apps/api/tests/sentencias.rs` y comprobar el contrato en `apps/api/tests/contrato.rs`.
6. Tras revisión independiente ejecutar `~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh` y después `~/.config/renaser-e2e/herramientas/pesado.sh scripts/e2e.sh`. Ambos deben salir en 0 sin filtrar la salida. Revisar los registros, la captura de cada pantalla y el consentimiento antes de pedir la aprobación visual.

Consultar la [evidencia de implementación](evidencia.md) para distinguir las pruebas ejecutadas de los pasos pendientes.
