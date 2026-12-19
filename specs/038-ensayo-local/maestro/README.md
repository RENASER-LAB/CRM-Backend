# Carrusel de la página generada

La prueba de Rust carrusel_del_kit_para_navegador produce el cuerpo de prueba en target/ensayo-038/sondear.json. El laboratorio sirve únicamente el contenido de archivos bajo 127.0.0.1 en el puerto 38842. La muestra es estática. El receptor de registros se prueba con la API aparte.

Ejecutar en el turno pesado del arnés con el navegador de ensayo y Selenium local.

```sh
maestro test -p web --headless --screen-size 1440x960 specs/038-ensayo-local/maestro/carrusel.yaml
```

El 19 de diciembre el flujo devolvió 0 en la muestra de 41e81b2. Comprobar en las tres capturas el cambio de Ada a Luz y el regreso a Ada, el indicador activo y la permanencia del precio. La ventana solicitada mide 1440 × 960 y el área de la captura mide 1440 × 817. La comparación visual de 390 × 844 y 1440 × 900 corresponde al ensayo separado de 036.
