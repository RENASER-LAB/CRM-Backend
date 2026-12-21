# B4 · Páginas del cuestionario, gracias y privacidad

El agente secundarias lleva la parte de [T004](tasks.md) de 033-R11 que cubre los componentes 19, 20 y 21 del kit y la política de privacidad. Rama local `codex/b4-estados`. La aprobación de B4 del 19 de diciembre de 2026 cubre el portado del diseño según 024 §16b. La aprobación del resultado visual queda con Ricardo.

1. Reproducir las páginas de `landing-service/sitio/src/eventos/ejemplo` y los estados del kit del original `96d36777` en el adaptador de salida del generador. El ejemplo personaliza la cabecera de registro y la página de gracias. Se mantienen marca, tema, estilos del formulario y el motor de la 038. Las rutas y las fechas salen de los datos de la campaña.
2. Mantener la casilla obligatoria del primer paso inicialmente desmarcada, según lo aprobado para 031 el 18 de diciembre. Mostrar el consentimiento de la versión del CRM. Mantener el resultado de revisión manual sin pago, boleto, grupo ni conversiones según la 038. Las solicitudes de prueba se quedan en local.
3. Mostrar el aviso de borrador y los párrafos de la marca solo en el ejemplo de privacidad que los proporciona. Los textos de ensayo y las preguntas de la marca se guardan como datos separados de la plantilla. No publicar el borrador.

Las plantillas usan el escape HTML y los [filtros](https://docs.rs/minijinja/3.1.0/minijinja/filters/index.html) de [MiniJinja](https://docs.rs/minijinja/3.1.0/minijinja/syntax/index.html) y el [contexto JSON](https://docs.rs/serde_json/1.0.157/serde_json/value/enum.Value.html) ya autorizados. No cambian el contrato HTTP, los permisos, la base de datos ni las dependencias. Los componentes van en `modules/generador/outbound/kit/original/secundarias.{html,css,js}`, con pruebas en `src/kit/original_secundarias.rs` y el ejemplo en `secundarias.json`. El agente principal incluye la pieza en el kit común.

El criterio de entrega exige comprobar en la integración el orden de los pasos, el texto del consentimiento, horas, cabecera desplegable, estados de gracias y texto de privacidad con `pesado.sh cargo test --locked -p generador-outbound original_secundarias`. Aplicar [la comparación de la 033](quickstart.md) a 390 y 1440 px con el 0,1 % por tramo y rechazo de toda diferencia sin aprobar. La revisión, las verificaciones rápida y completa, E2E y Maestro se hacen sobre la rama integrada. No se acredita la paridad con solo pasar la prueba de marcado.

## Secuencia de T004

1. Preparar el ejemplo y el cuestionario con la introducción original, los nueve títulos, la privacidad y los datos del cliente de ensayo. Verificar las claves y el orden contra el JSON de ejemplo.
2. Portar el formulario y su cabecera, la confirmación y la privacidad. Comprobar sintaxis JavaScript y formato de pruebas. Registrar el resultado del cotejo de HTML y la revisión del formulario en la rama conjunta.
3. Entregar el cambio al agente principal para verificar las capturas e interacciones de cada estado de acuerdo con los criterios anteriores.

## Continuación de T004 · 19 de diciembre de 2026

El agente secundarias compara la cabecera plegada, el foco, la casilla marcada, los errores de contacto con consentimiento, las preguntas de los siguientes pasos y gracias sin calificar. Cada estado se abre en sesiones aisladas de 036 con reloj fijo, usando el original compilado con ambas decisiones aprobadas y el sitio de Rust. La revisión manual es una comprobación adicional de la 038 sin antecedente en Astro. Debe mostrar el aviso sin boleto, pago, grupo ni conversión.

Desde la raíz de la integración con `B4_REFERENCIA` apuntando a la carpeta que creó `referencia.sh`, los archivos ya generados en `rust/`, `RENDER_LOCAL` apuntando a la carpeta `render` de la 036 y el ejemplo `paridad` compilado, ejecutar el siguiente comando.

```bash
~/.config/renaser-e2e/herramientas/pesado.sh node specs/033-revision-local/paridad/estados.cjs
```

El script imprime la carpeta bajo `target/` donde deja los JSON completos por estado y el informe del comparador Rust. Se puede elegir la carpeta con `B4_ESTADOS` y el binario con `PARIDAD`. El recorrido sin argumentos es la prueba completa. Para repetir un caso durante el diagnóstico, agregar su nombre como argumento, por ejemplo `plegado` o `paso-3`.

Las sesiones usan Playwright 1.63.0 y el reloj del 10 de noviembre a las 10 a. m. de Lima, antes de la cita de ejemplo. El comprobador usa [capturas sin animación](https://playwright.dev/docs/api/class-page#page-screenshot) y conserva todos los píxeles de cada página, además de los avisos reales de la 036. Un aviso de contraste, un fallo de recurso o una diferencia de píxeles hacen fallar el ensayo. Los casos `revision` y `sin-consentimiento` comprueban el comportamiento adicional del CRM en los dos tamaños. El ejemplo histórico valida el consentimiento al final, por lo que no existe un par equivalente para ese rechazo en el primer paso.
