# Reproducir el sitio nativo en local

La rama de trabajo es `codex/sitio-038`. La especificación `e360aca` se reaplicó como `9a58b3d` sobre `4674340` de 033 para comprobar el kit con la revisión del generador. La corrección de R8 `460356e` de 033 se incorporó como `a8632e4`. La integración también necesita las rutas de 038-dominio-local y el navegador de 036.

## Construcción

El paquete de desarrollo está en `modules/generador/outbound/kit/web`. Se usaron Node 22.23.4 y npm 10.9.9. Desde ese directorio, `npm ci --ignore-scripts --no-audit --no-fund` instala las versiones del archivo de bloqueo. Si hay caché completa se puede añadir `--offline`. El despliegue del API y la generación de cada página usan los archivos registrados en `compilado/` e incluidos en Rust. Ni el API ni los ZIP necesitan Node, npm o un CDN.

- `npm run comprobar` compara los cinco recursos con su construcción en memoria y falla si un byte difiere.
- `npm run compilar` actualiza los recursos al cambiar las fuentes del kit. Se versionan junto con el cambio que les da origen.
- Solo se compilan los componentes locales y una lista fija de clases. Los datos del cliente llegan a MiniJinja como valores. La composición y el acento pasan primero por las validaciones del kit.
- React DOM monta los controles sobre la lista ya presente en el HTML. Con los scripts desactivados quedan las diapositivas y su desplazamiento nativo. Con JavaScript se puede usar el tacto, los botones o, al enfocar la lista, las flechas, Inicio y Fin. La preferencia del dispositivo desactiva el movimiento suave. Consultar la [guía de carruseles de W3C](https://www.w3.org/WAI/ARIA/apg/patterns/carousel/) y las fuentes técnicas del [plan](plan.md).

## Ensayo de la pieza

Desde la raíz de la rama, con los módulos de desarrollo disponibles y Docker local, ejecutar

```bash
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
~/.config/renaser-e2e/herramientas/pesado.sh specs/038-sitio-nativo/probar.sh
~/.config/renaser-e2e/herramientas/pesado.sh scripts/verificar.sh --rapido
```

El ensayo hereda las pruebas de revisión y campañas de 033, con una base desechable y un doble HTTP del navegador. La prueba `carrusel_del_kit_para_navegador` exporta `target/ensayo-038/sondear.json` para el POST local `/pagina/sondear` de 036. Contiene dos ponentes de ensayo, una sesión de 2031 y seis casos de cuestionario, con mediciones solicitadas a 390 × 844 y 1440 × 900. Las páginas viajan como texto y los recursos como bytes hexadecimales. La muestra no contiene datos de una campaña real ni claves. El recorrido en navegador y Maestro es independiente de esta prueba.

## Rutas y versiones

El ZIP guarda cada activo como `v/{sha256}/{carpeta}/{nombre}`. La huella minúscula corresponde a los bytes exactos del archivo. En `sitio/` están `estilos.css`, `motor.js`, `carrusel.js`, `unbounded.woff2` y `hanken.woff2`. En `medios/` están las fotos WebP preparadas, el MP4 ligero y su cartel JPEG. Los enlaces de las fuentes en el CSS parten de la ubicación de la hoja de estilos.

La portada usa `./` y las páginas secundarias `../`. Los enlaces de página terminan en barra. El POST relativo usa `registro` sin barra. El motor añade la marca de prueba y la atribución a la navegación interna. El servidor de campañas decide el acceso a cada recurso antes de servirlo. Solo la portada incluye el programa de React y las diapositivas.

Las vistas autenticadas de portada y gracias se leen de `_fuentes/vistas/`. Llevan estilos, tipografías y fotos incorporados para la respuesta con sandbox, sin JavaScript ni video. Un ZIP antiguo sin vistas conserva su lectura anterior. Los recursos privados nunca se ofrecen por la ruta pública de activos.
