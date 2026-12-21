# 041 · Tareas

| # | Pieza | Responsable | Carpeta y rama | Termina cuando |
|---|---|---|---|---|
| T0 | Spec, plan, tipos del plan de edición y puertos comunes | agente principal | `studios`, `feature/studios` | compila |
| T1 | Dominio, casos de uso, migraciones, PostgreSQL, rutas, permisos, OpenAPI y composición | implementador A | `studios-nucleo`, `feature/studios-nucleo` | pruebas unitarias, de integración y de seguridad en verde |
| T2 | Montaje y control de calidad con FFmpeg, transcripción con Whisper, agente sobre `ia-api` y skills | implementador B | `studios-montaje`, `feature/studios-montaje` | un MP4 real sale de un video de prueba |
| T3 | Frontend: marcas desde la API con su alta, y pantalla Studios | implementador C | repositorio `crm-prototipo`, `feature/studios-y-marcas` | `npm run verificar` en 0; sin fusionar hasta que el dueño apruebe el diseño |
| T4 | Integración, E2E, revisión y verificación | agente principal, revisor y verificador | `studios` | `verificar.sh` y `e2e.sh` en 0 |

T1 no toca `outbound/src/{montaje,agente,transcripcion,skills}`. T2 solo toca esas carpetas, sus pruebas y sus líneas en `outbound/Cargo.toml`.
