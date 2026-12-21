# Ensayo de la 039

En la rama local `codex/importadas-039` desde `917b967`, los trabajos pesados usaron `~/.config/renaser-e2e/herramientas/pesado.sh` con `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0`. Se usó PostgreSQL 18 desechable de `scripts/bd-prueba.sh` con `EXIGIR_BD=1`, las dos conexiones de ensayo y el rol restringido de la aplicación.

## Evidencia reproducible

| Comando | Resultado |
| --- | --- |
| `cargo build --locked -p crm-api --bin crm-api` | Salida 0 en `d7b54fe`. SHA-256 del binario `614f58ab64be6c2fd6cc4181bff7b7639bf5d42093cada5a05dd101a31f88aa3`. |
| `cargo test --locked --offline -p campanas-application --lib` | Salida 0. Pasaron 5 casos, incluidas las dos carreras por agenda. |
| `cargo test --locked --offline --no-fail-fast -p crm-api --test campanas --test campanas_seguridad --test contrato --test sentencias -- --nocapture` | Salida 0 en `d7b54fe`. Pasaron 12 pruebas de campañas, 10 de seguridad, 7 de contrato y 4 de sentencias. |
| `cargo test --locked --offline -p crm-api --test campanas importadas:: -- --nocapture` | Salida 0. Un recorrido aislado con generador habilitado, dos empresas y dos selecciones simultáneas. |

Los límites de la prueba de importaciones en `e04f919` corresponden a los máximos observados en los dos órdenes de la carrera. Guardar hizo 38 viajes a PostgreSQL y el reintento 37. El listado hizo 31, la descarga original 35 y las dos selecciones concurrentes juntas 51 o 58. La lectura de la ficha de una subida incluye una consulta en lote de agenda. Las cifras de los diseños generados mantienen los topes de 037.

## Incidentes y cobertura

- I-001. La medición inicial registraba cero consultas. El ensayo instala un suscriptor local para toda la sesión y renueva el interés por los eventos de SQLx después de la preparación en `apps/api/tests/campanas/importadas.rs:10`.
- I-002. La vista heredada aceptaba el tipo ZIP sin verificar la procedencia. `modules/campanas/application/src/use_cases/generacion.rs:287` contrasta origen y archivo en la misma lectura. `apps/api/tests/campanas/importadas.rs:223` recupera el ZIP desde una edición HTML y exige 404 en las tres salidas del kit.
- I-003. La lectura del original para determinar el formato podía coincidir con una reprogramación. `modules/campanas/application/src/use_cases/disenos.rs:129` vuelve a confirmar la agenda con la operación de 035. La prueba de la línea 242 mantiene el identificador y cambia la hora durante la lectura.
- I-004. La prueba de la campaña homónima en `apps/api/tests/campanas/disenos.rs:285` admitió el nuevo guardado y conserva el rechazo a la referencia prestada. El recuento de auditoría distingue ambas campañas.
- I-005. En `apps/api/tests/campanas/importadas.rs:234` la segunda selección puede detectar el conflicto al cargar la ficha (51 viajes entre ambas) o al tomar el candado (58). El segundo orden añade la lectura del origen (BEGIN, ámbito, SELECT y COMMIT) y el intento de escritura (BEGIN, ámbito y SELECT). En ambos casos se conserva un solo cambio y una sola auditoría.
- La ficha confirma edición y montaje en `apps/api/tests/campanas.rs:1181` y `apps/api/tests/campanas/systeme.rs:453`. Al recuperar el mismo archivo publicado se exige otra revisión y un mapa válido, sin cambiar el contenido público.

El contrato de archivos entrega el MIME con el contenido. Para guardar se lee el original dentro de los límites de carga de 035, sin duplicar los bytes en la base. El formato no indica si el HTML se pegó o se seleccionó. La verificación completa y el E2E quedan a cargo del verificador independiente.

## Repetición tras la revisión

En `e04f919` se ejecutaron `scripts/verificar.sh --rapido`, las 33 pruebas HTTP y de integración de la tabla y tres repeticiones aisladas de `importadas::`. La tanda devolvió 0. El registro local quedó en `target/i039/regresion.log`, líneas 7257, 7333, 7349, 7362, 7530, 7575, 7620 y 7665. Las tres repeticiones registraron el conflicto temprano. La corrida anterior en `target/i039/final.log:7307` registró los 58 viajes de la otra secuencia. Los cambios posteriores a `d7b54fe` afectan únicamente las pruebas y la evidencia. El binario conserva la misma huella. El manifiesto advierte sobre dos dependencias del workspace sin uso y cargo deny sobre una excepción sin coincidencias.
