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

## Cómo se habilita el ensayo

Con `CRM_DIRECCION=127.0.0.1:5100`, la variable `CRM_DOMINIOS_LOCALES=taller.localhost=<empresa>:<marca>,otro.localhost=<empresa>:<marca>` usa los UUID de las empresas y marcas de prueba. Solo acepta nombres únicos bajo `.localhost`, una dirección de escucha de bucle local y un puerto explícito. Sin esa variable se conserva el servicio por código habitual. El dominio se compara con el único `Host` recibido, incluido el puerto de escucha. En una URI absoluta también debe concordar la autoridad. Se ignoran `Forwarded` y `X-Forwarded-Host`. Solo `localhost`, `127.0.0.1` y `[::1]` en el puerto configurado llegan a la API en este modo.

La URL cambia con el PUT de la landing completa. Requiere permiso de edición, versión vigente, par de dominio y ruta válidos o ambos vacíos, y dirección disponible. El equipo conserva los identificadores de preguntas si desea mantenerlas. La campaña publicada sigue sirviendo el archivo aprobado al guardar contenido o generar otra versión. Una reasignación explícita surte efecto cuando se confirma el guardado. Si una dirección coincide con dos asignaciones, por ejemplo `/lima` y `/lima/`, la visita falla con el mismo 404 que una dirección desconocida.

## Recursos del ensayo firmado

El GET de HTML de ensayo emite `rn_activos` con atributos `HttpOnly`, `SameSite=Strict`, sin `Domain` y con `Path` limitado a la carpeta `v/` de esa página, también bajo `/l/{codigo}/`. La vigencia es de hasta 300 segundos y termina como máximo cuando vence el enlace. La firma cubre empresa, campaña, archivo aprobado, host, base y plazo. En la ruta por código la cookie transporta además los tres identificadores para poder verificar su firma antes de abrir la transacción. No contiene la marca de registro ni las credenciales del equipo. El servidor rechaza el permiso tras la suspensión, el cierre de campaña o el reemplazo del archivo. El HTML, el registro y la medición siguen requiriendo su propia autorización.

La apertura del paso 6 con dominio asignado requiere entregar la portada de prueba con la marca válida. Un HEAD, un acceso por código, una petición de activo o una apertura manual carecen de ese efecto. La condición de escritura exige que la asignación y los dos identificadores de archivo coincidan con la aprobación y evita duplicar la apertura.

## Alias sin barra en la API

En GET y HEAD de `/l/{codigo}`, todo código sintácticamente válido recibe 307 y una cabecera `Location` con `/l/{codigo}/` y la consulta original, incluidos los parámetros repetidos y la firma del ensayo. El alias omite caché, cookies y referencias externas. No consulta la campaña. Los códigos mal formados conservan el 404. El destino con barra aplica los controles habituales de publicación y ensayo. Así `./` permanece dentro de la campaña.
