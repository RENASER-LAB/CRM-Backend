# Tareas · 033

Responsable único de la pieza y sus pruebas T001–T007 en `feature/b4-revision` · agente `revision_b4`. Un trabajo en curso. La aceptación visual pertenece a Ricardo.

## Preparación y fundamento

- [ ] T001 Contrastar `specs/033-revision-local/contrato.md` con 036 y validar las dos muestras como JSON. Confirmar formatos, aislamiento y rechazo de rutas ajenas.
- [ ] T002 Comprobar dependencias de `Cargo.toml` y `modules/generador/outbound/Cargo.toml` contra 024 §17 y probar transporte acotado, contrato y respuesta inválida en `modules/generador/outbound/src/revision/`.

## H1 · Revisión funcional

- [ ] T003 [US1] Incorporar controles R1–R4 y casos que pasan y fallan por control en `modules/generador/domain/src/revision/`, `modules/generador/outbound/src/paquete.rs` y `apps/api/tests/campanas.rs`. Verificar que la ronda tardía no cambia la entrega y que un parcial y un completo comparten identificador.

## H4 · Paridad

- [ ] T004 [US4] Comparar las capturas R11 y detectar una diferencia visible no aprobada en `modules/generador/outbound/src/revision/paridad.rs`. Conservar las dos vistas y las decisiones fechadas en la evidencia del arnés.

## H2 · Referencias

- [ ] T005 [US2] Consultar recursos con permiso y última campaña por marca para R5–R7 en `modules/anuncios/outbound/src/medios.rs` y `modules/campanas/outbound/src/parecido.rs`. En `modules/generador/domain/src/revision/` probar tres referencias, como máximo un molde, comparación sin antecedente y rechazo de URL internas.

## H3 · Juez visual

- [ ] T006 [US3] Implementar R8–R10 en `modules/generador/application/src/revision.rs` y `modules/generador/outbound/src/revision/`. Comprobar fallos del juez, tope de dos rondas, recuperación de la última página válida, límites del diseñador y protección del editor.

## H5 · Medios

- [ ] T007 [US5] Integrar y probar R12 en `modules/generador/outbound/src/videos.rs`, `modules/campanas/outbound/src/paquete.rs` y `docs/api/openapi.json`. Comprobar video a 720p con póster, omisión sin conversor, orden, privacidad y permiso.

## Integración y evidencia

- [ ] T008 Principal, revisor y verificador por sus turnos. Ejecutar las pruebas de `specs/033-revision-local/quickstart.md`, comprobar los registros y entregar a Ricardo las diferencias visuales pendientes.

T001 y T002 preceden a H1, la primera entrega comprobable. H4 y H2 usan las mismas capturas, H3 usa la revisión funcional y H5 usa el acceso a recursos de H2. Mientras las demás ramas trabajan en sus propios archivos, 036 prepara el sondeo y la paridad, 034 prepara ajustes y fotos y 035 protege las subidas. T008 exige las piezas integradas.
