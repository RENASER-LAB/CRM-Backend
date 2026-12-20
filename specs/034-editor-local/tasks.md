# Tareas de la 034 · Editor local

**Responsable único de la implementación y las pruebas de esta pieza** — agente `editor_b4` en `feature/b4-editor`. Una tarea a la vez. El principal coordina los turnos compartidos. Ricardo decide, aprueba y fusiona. Revisión y verificación corresponden a agentes distintos de quien implementa.

## Preparación y contrato

- [x] T001 Registrar en `specs/034-editor-local/plan.md` la decisión de Ricardo sobre el plan y la migración de IA. Confirmar turnos de integración y base aislada con el principal. La evidencia es la fecha y el alcance aprobado en el artifact.
- [x] T002 Preparar en `apps/api/tests/campanas/editor_local.rs` las campañas de ensayo y las pruebas de acceso de 034-R8 según `specs/034-editor-local/contracts/http.md`. Para cada función comprobar el fallo antes de implementarla y mantener su prueba junto al cambio.

## US1 · Ajustes persistentes (P1)

- [x] T003 [US1] Implementar en `modules/generador/domain/src/ajustes.rs` las 24 propiedades y límites de [contrato](contracts/http.md). Probar el corte a 900 px, orden, reglas vacías e intentos de cargar contenido externo. Evidencia de 034-R1 y 034-R2 con pruebas unitarias.
- [x] T004 [US1] Conectar GET y PUT en `modules/generador/inbound/src/lib.rs` por sus casos de uso y `modules/campanas/api/src/generacion.rs`. Guardar solo ajustes con versión y auditoría. Probar en `apps/api/tests/campanas/editor_local.rs` recuperación, eliminación, conflicto concurrente y acceso ajeno para 034-R1, 034-R2 y 034-R8.
- [ ] T005 [US1] Aplicar el CSS al final del diseño en `modules/generador/outbound/src/kit.rs`. Integrar la revisión de 033 en `modules/generador/outbound/src/paquete.rs`. Comprobar 034-R1 a 034-R3 con dos tamaños de pantalla, el aviso por selector sin destino, la entrega obsoleta y la huella pública sin cambio.

## US3 · Fotos de ponentes (P1)

- [x] T006 [US3] Tras aprobar la migración, ampliar `modules/ia/outbound/migrations/0008_imagen_campana.sql` y `modules/ia/outbound/src/landings.rs`. Probar actualización desde 0006, aislamiento de publicaciones y recuperación de texto e imagen por claves independientes para 034-R6.
- [x] T007 [US3] Implementar el pedido, el despacho y la consulta privada en `modules/generador/application/src/lib.rs`, `modules/generador/inbound/src/lib.rs` y `modules/generador/outbound/src/trabajos.rs`. Usar el simulador y probar 034-R6 y 034-R8 con 1, 3 y 4 fotos, referencia ajena, permiso perdido, cancelación, reserva vencida y reintento.
- [ ] T008 [US3] Aprobar por archivo mediante `modules/anuncios/api/src/lib.rs` y su adaptador. Verificar el permiso del padre también en `modules/anuncios/outbound/src/lectura.rs`. Probar en `apps/api/tests/campanas/editor_local.rs` la doble aprobación, la interrupción entre módulos y la exclusión del resto de fotos del paquete para 034-R7 y 034-R8.

## US2 · Cuestionario y textos (P2)

- [x] T009 [US2] Proponer con texto simulado en `modules/generador/application/src/cuestionario.rs` y validar mediante campañas. Comprobar 034-R4 y 034-R8 con filtro y sin él, exclusiones, propuesta inválida y ningún cambio en el cuestionario guardado.
- [x] T010 [US2] Copiar las preguntas activas por el flujo de guardado de `modules/campanas/outbound/src/escritura.rs`. Probar 034-R5 y 034-R8 en `apps/api/tests/campanas/editor_local.rs` con origen ajeno, identificadores nuevos, respuestas previas, versión, consentimiento conservado y revisión pendiente.

## Entrega y evidencia

- [x] T011 Integrar por turno las rutas en `docs/api/openapi.json`, el contrato de `apps/api/tests/contrato.rs` y la medición de `apps/api/tests/campanas/editor_local.rs`. Medir cada ruta, demostrar los rechazos de seguridad fallando y restaurados, y añadir el recorrido de la 034 en `scripts/e2e.sh`. Acreditar los ocho escenarios con `scripts/aceptacion.sh`.
- [ ] T012 Solicitar la revisión independiente contra `specs/034-editor-local/spec.md`, después verificación completa y E2E según [guía](quickstart.md). Registrar comandos, salidas, archivo y línea, y solicitar a Ricardo la aprobación visual de cualquier diferencia.

La [evidencia local](evidencia.md) distingue las comprobaciones ya ejecutadas de la revisión conjunta, incluida la cobertura pendiente de T005 y T008.

## Orden y dependencias

T001 → T002 → T003–T005 → T006–T008 → T009–T010 → T011 → T012. El primer recorrido demostrable es guardar y regenerar con ajustes. La revisión de 033 y el montaje de B5 pueden prepararse en sus carpetas mientras se implementa cada recorrido. La integración de 033 en T005 requiere el mapa final del kit. B5 conserva el montaje por separado. Los turnos de compilación usan `pesado.sh`.

## Revisiones de 034, editor_b4

- [x] T013 Limitar las propuestas a preguntas permitidas y demostrar que se descartan las indicaciones sensibles con aviso.
- [x] T014 Verificar procedencia, campaña, archivo aprobado y preguntas de la versión previa. Probar recuperación de la regla y conservación sin calificar para revisión manual.
- [x] T015 Ejecutar por turno pruebas de rechazo, unidad, integración, contrato, arquitectura y verificación rápida. Adjuntar evidencia y traspaso del lock.
- [x] T016 Reservar Sí y No para opciones y probar el mismo UUID tras perder y recuperar el ZIP, con fila abierta o cerrada.
- [x] T017 Diferenciar la revisión manual en el 202 para completos y reintentos. Probar que el estado no depende de la existencia del contacto.
