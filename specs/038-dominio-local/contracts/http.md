# Acuerdo con el kit de 038

La misma página usa como base de documento `./` para la portada y `../` para páginas hijas. La entrada del visitante es `http://taller.localhost:<puerto>/` o una ruta configurada como `/lima/`. La API conserva `/l/{codigo}/`. Las rutas siguientes se resuelven desde la portada.

| Método y ruta | Respuesta |
| --- | --- |
| GET o HEAD de la base, `index.html`, `registro/`, `gracias/`, `privacidad/` o el `index.html` de cada una | Página aprobada, sin caché larga. Una dirección sin barra final que identifica un directorio debe llegar a su forma con barra en el mismo origen. |
| GET o HEAD `v/{huella}/medios/{nombre}` | MP4, JPG o WebP verificados. |
| GET o HEAD `v/{huella}/sitio/{nombre}` | CSS, JavaScript o WOFF2 verificados. |
| GET `medicion.js` | Guion público existente con configuración de la campaña. |
| POST `registro` | El mismo receptor de `POST /l/{codigo}/registro` y su cuerpo original, incluida `marca_prueba`. |

Cada recurso tiene la misma ruta en el ZIP y la URL. La huella de cada archivo es su SHA-256 en 64 dígitos hexadecimales minúsculos. Nunca se exponen `_fuentes/`, listas de archivos ni un archivo arbitrario del ZIP. HTML y JS de medición se distinguen de los recursos de caché larga.

Durante el ensayo firmado, la portada recibe `?prueba=` y el kit lo traslada a los enlaces internos y la medición. La solicitud válida puede emitir una cookie temporal HttpOnly limitada al host, la ruta de los recursos versionados y al archivo aprobado de esa campaña. No da acceso a HTML, administración, registro ni a otros sitios. Los recursos de prueba usan caché privada desactivada y respetan la caducidad original.
