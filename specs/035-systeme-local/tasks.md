# 035 · Tareas del bloque B5

**Responsable de toda la pieza T12 y de sus pruebas** · Implementador B5 (`alcance_b5`) en `feature/b5-systeme`. Es el único responsable de la migración de campañas. El principal coordina la integración con B4 y las intervenciones en archivos compartidos. El revisor y el verificador son independientes. Ricardo decide y fusiona.

## Preparación y datos

- [x] T001 Registrar en `specs/035-systeme-local/plan.md` la aprobación del artefacto por Ricardo, su alcance y fecha. Confirmar turno de manifiestos, contrato público y pruebas compartidas con el principal antes de modificarlos.
- [ ] T002 Incorporar en `Cargo.toml`, `Cargo.lock` y manifiestos de `modules/campanas` solo lo aprobado. Comprobar las funciones resueltas, licencias y fronteras en `architecture-tests`. Evidencia en la verificación rápida en 0 tras añadir las pruebas de aceptación.
- [ ] T003 Probar y añadir la migración descrita en [datos](data-model.md) bajo `modules/campanas/outbound/migrations/`. Mostrar que una fila anterior sigue legible, el objeto inválido falla y las garantías por empresa y descarte se mantienen.

## H1 · Carga y revisión

- [ ] T004 [US1] Probar y ampliar la subida en `modules/campanas/{inbound,application,outbound}`. R1 requiere fuente idéntica en HTML y ZIP, límites, rechazo de rutas inseguras y conservación de la aprobación.
- [ ] T005 [US1] Probar detectores en `modules/campanas/domain/src/` y revisión con juez simulado en `modules/campanas/application` y `outbound`. R2 exige los cuatro detectores, cita real, fallo del juez y concurrencia con un reemplazo. Adaptar los ejemplos de B1 que hoy omiten el formulario para que cubran el recorrido válido.

## H2 · Resolución y aprobación

- [ ] T006 [US2] Probar y guardar los resultados de cada ronda, su consulta y descarte en `modules/campanas`. En `apps/api/tests/` demostrar R3 con dos rondas del mismo archivo, motivo vacío, persona ajena, formulario y auditoría de un descarte válido.
- [ ] T007 [US2] Probar y unir ambas vías de aprobación en `modules/campanas/application/src/use_cases/` y `outbound/src/escritura.rs`. R4 exige 409 motivado, mapa completo, vigencia de la agenda y rechazo de carreras con ediciones y hallazgos.

## H3 · Entrega y registro

- [ ] T008 [US3] Probar y montar HTML y fragmento en `modules/campanas/outbound` y exponerlos en `inbound`. R5 exige hashes repetibles, texto preservado, medición local y descarga inalterada tras editar en B4.
- [ ] T009 [US3] Probar la selección de sesión y la entrega al receptor en `modules/campanas/api`, `modules/campanas/application/src/use_cases/publico.rs` y `modules/captacion`. R5 exige consentimiento, misma campaña, sesión válida elegida, reenvío idempotente y rechazo de fechas ajenas. Contrastar el recorrido sin selector.
- [ ] T010 [US3] Cubrir R6 y los recorridos integrados en `apps/api/tests/`, `docs/api/openapi.json` y `scripts/e2e.sh` con el principal. Probar restricciones por empresa y marca, ambas procedencias y compatibilidad con Pixel. Guardar las salidas de las pruebas de seguridad que fallan al romper su control y pasan tras restaurarlo. Medir dos veces el número de consultas.

## Revisión y entrega

- [ ] T011 Revisor de otro modelo. Contrastar el diff con `specs/035-systeme-local/spec.md`, la 024 y la constitución. Anotar hallazgos con rutas, líneas y pruebas. Volver al responsable de la pieza si hay correcciones.
- [ ] T012 Verificador independiente. Seguir [la guía](quickstart.md) para verificar y ejecutar E2E en el arnés, revisar `target/e2e/servicio.log` y entregar comandos y salidas sin filtrar. Exigir código 0 y evidencia del recorrido en navegador.
- [ ] T013 Principal. Reunir los comprobantes en `specs/035-systeme-local/pedido-de-cambios.md`, presentar a Ricardo los cambios visibles y registrar el alcance local y lo pendiente. Sin fusión.

Se ejecutan en orden, una por vez. H1 permite mostrar el informe sobre un archivo de prueba. H2 reutiliza esa revisión y H3 su aprobación. Solo B4 puede avanzar en paralelo en su propio trabajo sobre `ajustes`. Lo pesado se serializa con `pesado.sh`.
