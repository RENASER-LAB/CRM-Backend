# Prueba del kit en el laboratorio local

El 19 de diciembre de 2026 se probó el código de `9de5a1b`. La [guía de reproducción](quickstart.md) detalla la base, los comandos y los límites del ensayo.

## Construcción y tamaño

`npm --prefix modules/generador/outbound/kit/web run comprobar` devolvió 0. Los cinco archivos coinciden byte por byte con la recompilación. Carrusel de 226 021 bytes, utilidades Tailwind de 772, reglas de fuentes de 4 971, Unbounded de 50 904 y Hanken de 34 704.

Se preparó el árbol de desarrollo desde versiones ya instaladas y bloqueadas en el CRM y el generador de referencia. La caché local de npm carecía de la entrada de `@tailwindcss/node`. Se comprobó el plan de instalación con `npm ci --offline --dry-run --ignore-scripts --no-audit --no-fund`. Queda sin ensayar una instalación limpia desde el registro. `lightningcss` 1.33.0, MPL-2.0, ya era dependencia transitiva de desarrollo del CRM a través de `@tailwindcss/node`. La herramienta no viaja en el sitio. Las excepciones de licencias de Rust siguen intactas.

En la muestra sin fotos, al sumar HTML, hoja de estilos, ambas fuentes y scripts propios de cada página se obtuvieron 365 439 bytes en portada, 136 289 en registro, 132 622 en gracias y 131 960 en privacidad. Los programas suman 242 177 bytes en portada y 16 156 en las demás. El cálculo corresponde a los archivos empaquetados. Las mediciones de cada caso en navegador pertenecen a 036.

## Pruebas

- `scripts/aceptacion.sh` registró 417 de 417 escenarios con prueba. `scripts/aceptacion.sh --seguridad` contó 312 pruebas marcadas.
- `cargo test --locked -p generador-domain -p generador-application -p generador-outbound -p campanas-outbound` salió en 0. Pasaron 4 del dominio, 3 de aplicación, 20 del adaptador del generador y 3 de campañas.
- `modules/generador/outbound/src/kit/pruebas.rs:192` comprueba el contenido sin scripts y los controles. En la línea 226 se prueba la resolución de rutas, la omisión de una fuente, la sustitución del motor con su propia huella, la inyección de un script y el acceso a fuentes privadas. En la línea 329 se genera la solicitud de muestra para 036.
- `cargo test --locked -p crm-api --test campanas generador_local -- --show-output` salió en 0. Una prueba pasó en 7,71 s con PostgreSQL 18 local desechable y `EXIGIR_BD=1`. Hubo 31 viajes para la descarga y otros 31 para la vista previa. El recorrido de `apps/api/tests/campanas.rs:1496` contrasta la versión privada con la pública de ensayo y verifica el acceso denegado a `_fuentes/vistas/index.html`.
- `scripts/verificar.sh --rapido` salió en 0, con `advisories ok, bans ok, licenses ok, sources ok`. Quedan avisos de dependencias del manifiesto sin uso, versiones duplicadas de algunos crates y una excepción sin coincidencias en la comprobación de avisos.
- `npm ls --all --json` salió en 0 sin problemas registrados en el árbol de desarrollo.
- Se anuló de forma temporal solo la condición `programas_ok` de `modules/generador/outbound/src/revision/html.rs` en la carpeta aislada. `cargo test --locked -p generador-outbound sitio_completo_con_rutas_y_huellas` salió en 101 con `assertion failed: evaluar(&falsa).is_some()` en `modules/generador/outbound/src/kit/pruebas.rs:302`. Al restaurar el archivo original la misma prueba salió en 0. `git diff --exit-code` confirmó la restauración.

## Alcance pendiente

La comprobación de la pieza usa un doble de navegador. Quedan para integración la lectura de activos mediante el permiso temporal de 038-dominio-local, el editor, las alternativas de 037, el sondeo real de 036 y el recorrido de Maestro. El contenido de la página y las diapositivas se leen sin scripts. El envío al CRM requiere JavaScript, tal como avisa el formulario. La aprobación visual, la verificación completa y el E2E son pasos independientes.
