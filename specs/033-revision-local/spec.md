# 033 · Revisar la landing de una campaña antes de entregarla

Borrador del 19 de diciembre de 2026 · `feature/b4-revision` · B4 local de [024](../024-campanas-landings-leads/spec.md), con la revisión que quedó pendiente en [031](../031-generador-landing/evidencia.md).

Coordinación y Administración necesitan saber si la página permite registrarse desde un celular, qué problemas de presentación quedan y si el resultado respeta el diseño elegido. La revisión ocurre sobre la versión que se va a entregar. La aprobación de la página sigue siendo una decisión humana.

## Escenarios de uso y pruebas

### H1 · Evitar entregar una página que falla (P1)

Una página bonita que pierde registros impide cumplir la campaña. Se puede probar esta historia con una campaña de ensayo y una página que funcione, y repetirla con un defecto por vez.

1. **[033-R1]** Al generar, la persona con acceso obtiene por cada control aplicable su resultado, página, motivo y si impide entregar. Si falla un control obligatorio o falta su medición, no se entrega esa versión. Un aviso por sí solo permite entregarla. Un informe de otra ronda nunca valida la página actual.
2. **[033-R2]** En el primer paso, junto al contacto, la casilla de consentimiento empieza desmarcada y tiene el texto vigente. Sin aceptarla no se avanza ni se guarda o envía nada. El formulario corto lleva a gracias. Con varios pasos, el primer envío y el final comparten el identificador del registro. Corregir el teléfono inicia otro registro y, si el receptor exige un identificador nuevo, se reenvía una sola vez.
3. **[033-R3]** Con el cuestionario se ensayan respuestas que califican y que descalifican cuando el filtro lo permite. El servidor decide el resultado. El envío se cuenta una sola vez por registro. Solo el completo calificado habilita la inscripción, las conversiones y el aviso en el simulador. Una página pagada permite llegar al registro y muestra el pago al final. Un evento pasado cierra el registro y muestra un aviso.
4. **[033-R4]** El informe y las capturas quedan reservados a la empresa y la marca autorizadas. Al cancelar, perder permiso, cambiar la campaña o perder la reserva del trabajo durante la revisión, el resultado tardío no reemplaza la edición ni la página aprobada.

### H2 · Elegir referencias y distinguir el diseño (P2)

Coordinación puede orientar la composición sin reproducir contenidos ajenos. Se comprueba con referencias de prueba de dos marcas y un evento anterior.

5. **[033-R5]** Se reúnen tres referencias de la marca y las indicadas en el pedido, a 390 × 844 y 1440 × 900. Se puede elegir hasta un molde. Su ficha describe secciones, escala tipográfica, familias, colores, radios y movimiento. El diseño evita copiar textos, logotipos e imágenes de terceros. Las fuentes de ensayo reproducen las de Google Fonts.
6. **[033-R6]** Se rechazan referencias ajenas, desconocidas o dirigidas a la red interna antes de abrirlas. En local solo se admiten los ejemplos autorizados para el ensayo. Si faltan ejemplos de la marca se informa cuántos se pudieron revisar, sin completar la lista con los de otra.
7. **[033-R7]** Con molde, el informe compara la fuente principal, la paleta y el número de secciones y muestra ambas páginas en los dos tamaños. Sin molde, avisa si el diseño repite el acento y la tipografía de títulos del último evento de la marca. Si no hay antecedente se indica que la comparación no aplica. Ninguna comparación bloquea la entrega.

### H3 · Corregir defectos visuales sin perder la versión válida (P2)

La persona solicitante conserva una página utilizable incluso si el juez visual falla. Se prueba con un juez de ensayo y respuestas controladas.

8. **[033-R8]** Un juez distinto del diseñador examina las dos vistas de la página válida. Registra página, vista, gravedad, lugar, problema y arreglo sugerido. Un hallazgo alto o medio abre hasta dos rondas de correcciones. Uno bajo solo informa. Cada corrección pasa de nuevo por todos los controles.
9. **[033-R9]** Si una corrección introduce un bloqueo, altera contenido protegido o pierde una medición obligatoria, se recupera la última versión válida y su informe. Si el juez no está disponible, agota el tiempo o responde mal, se conserva la página con aviso. El juez nunca aprueba, publica ni provoca por sí solo el fallo de la generación.
10. **[033-R10]** Se revisan las propuestas del diseñador antes de usarlas. Se conserva el kit, los datos, el consentimiento, las preguntas y los ajustes de la persona. Si se interrumpe el diseño, solo se rescata con aviso una página comprobada. Sin cupo del diseñador se respeta la espera y el aviso acordados, sin cambiar a una conexión de pago.

### H4 · Comparar el ejemplo con el original (P1)

Ricardo debe poder ver las diferencias antes de aceptar el trabajo. Se ensaya el ejemplo reproducible del proyecto original y su equivalente generado.

11. **[033-R11]** Se comparan a 390 y 1440 px los 21 componentes, estilos y estados del ejemplo con el original. Solo se admiten diferencias visibles aprobadas y fechadas. Cambiar sin aprobación un color, una fuente, un espaciado o un componente hace fallar la comparación. Si faltan el original, una vista o el umbral configurado, la paridad queda sin acreditar.

### H5 · Usar los medios autorizados de la campaña (P2)

Se prueba con un video propio y uno de otra marca. El objetivo es que el visitante vea una vista previa antes de reproducir el video.

12. **[033-R12]** Al elegir videos propios autorizados de la marca, se conserva su orden y cada video sale hasta 720p con un póster. Sin conversor o ante un archivo que no se puede convertir, se omite el video con aviso. Se rechaza un recurso ajeno o sin permiso. Las fotos conservan el límite de 2000 px, calidad 82 y eliminación de metadatos.

### Casos límite

Una medición sin datos no cuenta como éxito. Se distingue entre una prueba que no corresponde a esa campaña, una prueba que no se pudo ejecutar y una que detectó un problema. Un fallo de la revisión obligatoria inicial impide la entrega. Una corrección visual opcional nunca descarta una versión válida.

## Requisitos

- Aplicar los controles de 024-R18 y R38. Bloquean la composición y los enlaces bajo la ruta de campaña, el uso del kit y de los datos del evento, el botón visible al abrir el celular, la carga del Pixel, el desplazamiento horizontal en celular, el exceso de peso, los recursos no permitidos, los errores de consola, la accesibilidad básica, el relleno y los recorridos de R2 y R3.
- Avisar sobre imágenes repetidas, recorte o deformación, texto cortado, casillas desalineadas, desplazamiento horizontal en escritorio, secciones ausentes, contraste, contenido oculto sin scripts, molde, parecido, ajustes perdidos y etapas del embudo ausentes o que no se activan. El juez también contempla secciones vacías, movimiento roto y elementos superpuestos.
- Revisar solo material autorizado de la misma campaña y marca. Ninguna captura ni respuesta de ensayo crea contactos, consume cupos del evento o dispara mensajes, pagos o conversiones reales.

### Entidades

El trabajo de una campaña contiene rondas. Cada ronda vincula su página, las mediciones y las capturas. El informe identifica la versión entregada y los intentos descartados. Las referencias pertenecen a la marca o al pedido. El molde elegido orienta el diseño. Los hallazgos del juez son sugerencias.

## Criterios de éxito

1. Cada control de 024-R18 y el de consentimiento tiene al menos una prueba positiva y una negativa y la gravedad prevista. La portada admite hasta 1,5 MB, el cuestionario y gracias hasta 500 KB cada uno y los scripts hasta 250 KB.
2. Los casos de registro de prueba no duplican envíos finales aceptados y producen cero efectos externos. En dos empresas de ensayo se rechaza todo acceso cruzado.
3. En los dos tamaños se documentan las comparaciones con el molde y el original. La diferencia fuera de las excepciones aprobadas queda por debajo del umbral configurado y ningún cambio visible queda sin decisión.
4. En todos los fallos del juez se mantiene la última entrega válida. Se prueban cero, una y dos rondas de corrección y se demuestra que no se inicia una tercera.

## Supuestos y límites

El ensayo usa un navegador local y dobles del diseñador, juez, referencias, fuentes y receptor de registro. Las fotografías de ponentes, la edición y las propuestas de preguntas se coordinan por separado. El servicio de captura se especifica en 036. Quedan fuera la navegación externa, los proveedores reales, la publicación y los cambios al frontend. El cierre de F24 sigue pendiente de los demás bloques y de Ricardo.

## Aclaraciones del 19 de diciembre de 2026

- En el ensayo se conserva la recalificación del servidor ya establecida por 024-R25, R26 y R38. La frase «quien no califica no llega» de R18 se aplica a los efectos de una inscripción calificada. El contacto y su resultado sí llegan al receptor simulado. Esta interpretación se incluye en el plan para revisión del dueño.
- La aprobación de la entrada única y la casilla inicial de la [031](../031-generador-landing/pedido-de-cambios.md) del 18 de diciembre se limita a lo mostrado en ese ensayo. No autoriza otras diferencias.
- Se usa un catálogo de ejemplos locales. El ensayo comprueba los rechazos de 024-A41 sin abrir enlaces externos. La revisión de ajustes observa el diseño final y no reescribe cambios del editor.
