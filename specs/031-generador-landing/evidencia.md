# Ensayo local del generador de campañas

Revisión del 18 de diciembre de 2026 en la rama `feature/generador-landing`, sobre `e91d5ce`. El servicio incluye el kit `bebeb0c` y los tres archivos de portada de `924ef37`. El diseñador se activa deliberadamente en local y no usa credenciales. La aprobación y la publicación siguen siendo operaciones separadas del CRM.

## Controles para reproducir

Se usa `~/.config/renaser-e2e/herramientas/pesado.sh` en cada turno. El entorno de compilación tiene `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` y `CARGO_INCREMENTAL=0`.

| Control | Referencia |
| --- | --- |
| Campaña y publicación mutuamente excluyentes y clave de campaña por empresa | `modules/ia/outbound/migrations/0007_campana.sql:2`, `apps/api/tests/campanas_seguridad.rs:465` |
| Autorización, repetición, recuperación de la respuesta perdida y cancelación | `apps/api/tests/campanas.rs:1230` |
| Ponente ausente, permiso revocado y sesión pasada | `apps/api/tests/campanas.rs:1276`, `apps/api/tests/campanas.rs:1477` |
| Generación y descarga, datos de marca, precio e informe | `apps/api/tests/campanas.rs:1333`, `modules/generador/outbound/src/paquete.rs:54` |
| Conservación de la página pública y privacidad de las fuentes | `apps/api/tests/campanas.rs:1385` |
| Recibo atómico, reinicio tras entregar y protección de la edición posterior | `modules/campanas/outbound/src/escritura.rs:380`, `modules/generador/application/src/lib.rs:271`, `apps/api/tests/campanas.rs:1428` |
| Recuperación de las claves del ensayo anterior solo por su solicitante | `modules/ia/outbound/src/landings.rs:37`, `apps/api/tests/campanas.rs:1457` |
| WebP, carrusel y vencimiento del permiso | `modules/generador/outbound/src/fotos.rs:19`, `apps/api/tests/campanas.rs:1535` |
| Casilla desmarcada, contenido del primer paso, escapes y rechazo del diseño ajeno | `modules/generador/outbound/src/kit/pruebas.rs:14` |
| Registro contra el servicio y comprobación de un único lead | `scripts/e2e/campanas.sh:60` a `scripts/e2e/campanas.sh:111` |

## Alcance

El ZIP incluye un informe estructural de la página. El campo `navegador` queda como `pendiente` porque el trabajador local no realiza la auditoría completa de navegación de R18. El ensayo de Maestro, el contraste visual y la decisión de Ricardo se documentan por separado. Los trabajos reales con la suscripción, la lectura de Meta, la importación y el cambio de entrega de publicaciones del issue 54 quedan fuera de este ensayo.

## Mediciones de consultas

Con la cuenta ya enlazada, una campaña de la misma empresa y el trabajador detenido, la batería de `apps/api/tests/campanas.rs:1586` obtuvo los siguientes viajes a PostgreSQL. Se usa el contador de `apps/api/tests/sentencias/registro.rs` que incluye el inicio de cada transacción. No representan los tiempos de respuesta ni la carga del trabajador.

| Operación | Viajes |
| --- | ---: |
| Generar con un ponente | 80 |
| Recuperar por clave | 31 |
| Consultar por id | 31 |
| Cancelar | 43 |
| Reintentar | 84 |
| Pedir cambios | 84 |
| Descargar | 31 |
| Abrir vista previa | 31 |

## Resultados del implementador

El 18 de diciembre de 2026 el servicio temporal de `specs/031-generador-landing/turno.sh` dejó un código de salida 0 en `target/turno-031.xM3ZVQ/salida` y el registro local en `target/turno-031.xM3ZVQ/registro.log`. La segunda medición reprodujo los ocho conteos y se fijaron como máximos en las pruebas. El cambio de producción de esta tanda termina en `09ae0b5`, las comprobaciones en `5b61e6e` y el turno en `1424fc7`.

| Comando en el turno | Resultado |
| --- | --- |
| `specs/031-generador-landing/probar.sh` | 35 pruebas correctas. Dominio 1, kit 7, campañas 8, seguridad de campañas 8, contrato 7, medición SQL general 4. Base PostgreSQL 18 efímera y obligatoria |
| `cargo test --locked -p architecture-tests` | 52 pruebas correctas |
| `scripts/verificar.sh --rapido` | Salida 0. Formato, compilación, Clippy, auditoría y licencias |
| `specs/031-generador-landing/probar-rechazo.sh` en turno separado | Salida 0. El ensayo intacto pasó. Al permitir sustituir la plantilla fija, la misma prueba falló con 101 en la copia aislada |

La comprobación rápida mostró avisos de manifiestos sobre dependencias preexistentes sin uso y de `cargo deny` sobre una excepción no utilizada. Se mantienen las reglas y excepciones originales. La verificación completa y la prueba integral del servicio quedan a cargo del verificador del arnés.
