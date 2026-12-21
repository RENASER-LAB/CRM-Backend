# Tareas de 038 dominio local

Responsable único de código y pruebas de esta pieza, `editor_b4` en `codex/dominio-038`. Una tarea en curso. El principal coordina archivos compartidos. Sitio-038 prepara navegación y empaquetado conforme a [contracts/http.md](contracts/http.md).

- [x] T001 Comprobar el contrato de `specs/038-dominio-local/plan.md`, la aprobación de Ricardo, el aislamiento local y el turno de la máquina. Acuerdo de activos con sitio-038 registrado en el contrato.
- [x] T002 [US3] Validar las rutas y las huellas de los activos en `modules/campanas/domain/src` y `modules/campanas/outbound/src/paquete.rs`. Probar D5 y D6 con un ZIP de ensayo y sus variantes rechazadas.
- [x] T003 [US1] Resolver la asignación local en `modules/campanas/application/src/use_cases` y `modules/campanas/outbound/src/lectura.rs`. Acreditar D1 a D3 y D5 con campañas distintas, edición, colisión y suspensión.
- [x] T004 [US1] Acreditar la apertura firmada en `modules/campanas/outbound/src/escritura.rs` con pruebas de vencimiento, host, empresa, campaña, archivo reemplazado y repetición. Demostrar D3 y D6.
- [x] T005 [US2] Aislar el dominio antes de entrar a la API en `apps/api/src` con la configuración local. Ejercitar D4 y D5 aun con una sesión válida, cabeceras reenviadas y rutas internas.
- [x] T006 [US3] En `apps/api/tests` y `scripts/e2e` comprobar D1 a D7, el contrato por código, el consentimiento y el registro único. Adjuntar medición de consultas y fallos negativos demostrados.
- [x] T007 Documentar evidencia en `specs/038-dominio-local`, solicitar revisión independiente y dejar al verificador los comandos completos de [quickstart.md](quickstart.md).

Orden T001 a T007. El lector de archivos se puede probar con el paquete de ensayo antes de recibir el kit. La evidencia conjunta del navegador necesita la integración del principal. Cada rechazo de seguridad requiere una prueba que falle al retirar el control y pase al restaurarlo.

[Evidencia local](evidencia.md). Revisión y verificación independientes a cargo del principal.
