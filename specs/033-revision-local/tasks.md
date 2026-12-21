# Tareas · 033

Responsable único de la pieza y sus pruebas T001–T007 en `feature/b4-revision` · agente `revision_b4`. Un trabajo en curso. La aceptación visual pertenece a Ricardo.

## Preparación y fundamento

- [x] T001 Contrastar `specs/033-revision-local/contrato.md` con 036 y validar las dos muestras como JSON. Confirmar formatos, aislamiento y rechazo de rutas ajenas.
- [x] T002 Comprobar dependencias de `Cargo.toml` y `modules/generador/outbound/Cargo.toml` contra 024 §17 y probar transporte acotado, contrato y respuesta inválida en `modules/generador/outbound/src/revision/`.

## H1 · Revisión funcional

- [x] T003 [US1] Incorporar controles R1–R4 y casos que pasan y fallan por control en `modules/generador/domain/src/revision/`, `modules/generador/outbound/src/paquete.rs` y `apps/api/tests/campanas.rs`. Verificar que la ronda tardía no cambia la entrega y que un parcial y un completo comparten identificador.

## H4 · Paridad

- [x] T004 [US4] Comparar las capturas R11 y detectar una diferencia visible no aprobada en `modules/generador/outbound/src/revision/paridad.rs`. Conservar las dos vistas y las decisiones fechadas en la evidencia del arnés.

## H2 · Referencias

- [x] T005 [US2] Consultar recursos con permiso y última campaña por marca para R5–R7 en `modules/anuncios/outbound/src/medios.rs` y `modules/campanas/outbound/src/lectura.rs`. En `modules/generador/domain/src/revision/` probar tres referencias, como máximo un molde, comparación sin antecedente y rechazo de URL internas.

## H3 · Juez visual

- [x] T006 [US3] Implementar R8–R10 en `modules/generador/application/src/revision.rs` y `modules/generador/outbound/src/revision/`. Comprobar fallos del juez, tope de dos rondas, recuperación de la última página válida, límites del diseñador y protección del editor.

## H5 · Medios

- [x] T007 [US5] Integrar y probar R12 en `modules/generador/outbound/src/videos.rs`, `modules/campanas/outbound/src/paquete.rs` y `docs/api/openapi.json`. Comprobar video a 720p con póster, omisión sin conversor, orden, privacidad y permiso.

## Integración y evidencia

- [x] T008 Principal, revisor y verificador por sus turnos. Ejecutar las pruebas de `specs/033-revision-local/quickstart.md`, comprobar los registros y entregar a Ricardo las diferencias visuales pendientes.

T001 y T002 preceden a H1, la primera entrega comprobable. H4 y H2 usan las mismas capturas, H3 usa la revisión funcional y H5 usa el acceso a recursos de H2. Mientras las demás ramas trabajan en sus propios archivos, 036 prepara el sondeo y la paridad, 034 prepara ajustes y fotos y 035 protege las subidas. T008 exige las piezas integradas.

### Continuación de T004 y T008 · 19 de diciembre de 2026

- [x] T004a · editor_b4 en codex/b4-portada. Portada original, 11 secciones en orden, componentes, estilos y pruebas, sin inventar datos.
- [x] T004b · secundarias en codex/b4-estados. Registro, cabecera, gracias y privacidad. Probar consentimiento, revisión manual y cuestionario.
- [x] T004c · contraste_b4 en codex/b4-contraste, 036. Medición de fondos incompletos con un control negativo y aviso si falta información.
- [x] T004d · principal en codex/b4-paridad. Integrar plantillas y recursos con datos autorizados, cotejar las dos vistas a reloj fijo, comprobar los 21 componentes y ejecutar Maestro en local. Reutilizar el motor, fuentes y reglas del kit. [Sintaxis MiniJinja 3.1](https://docs.rs/minijinja/3.1.0/minijinja/syntax/), [serde_json 1.0.157](https://docs.rs/serde_json/1.0.157/serde_json/value/enum.Value.html) y fuentes de research.md.
- [x] T008a · revisión independiente y luego verificador. Verificación rápida, completa y E2E por el arnés según quickstart.md. El dueño recibe las capturas y decide sobre la aceptación visual.

Ricardo confirmó el 19 de diciembre un umbral de 0,001 (0,1 %) por tramo. Se conserva el control más estricto de A66. Comparar sin máscaras contra el ejemplo y repetir aplicando solo las excepciones de 031 del 18 de diciembre a la referencia. Un cambio deliberado de color debe fallar. Conservar los informes y distinguir el catálogo de ejemplos de los datos de cada campaña. Nunca trasladar la información del ejemplo a una campaña ajena.

19/12/2026 · [Ensayo T004](paridad/README.md). La comparación en 036 b4a61e8 dio salida 0 en 61 tramos de páginas, sin píxeles diferentes tras aplicar las dos excepciones. Los informes separados del original intacto y de la alteración de color devolvieron 1 como se esperaba. En ambos anchos se identificaron las 21 piezas y Privacidad. El flujo de Maestro Web pasó con 12 capturas. La verificación de T008 y la decisión del dueño se registran por separado.

T008 · Verificación conjunta de `320b621c` y `03a5676` en el [pedido de cambios local](pedido-de-cambios.md). Dos corridas consecutivas de las páginas con el medidor final y el control de estabilidad pasaron tras el intento rechazado. La aceptación del dueño se conserva aparte.
