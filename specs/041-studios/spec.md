# 041 · Studios: producciones de video por marca

**Pedido por:** el dueño · **Fecha:** 2026-12-20 · **Estado:** en main desde el 2026-12-21 (#124), apagado
**Origen:** «RENASER STUDIOS · Plan Maestro» (documento del cliente) y los pedidos del dueño del 2026-12-20: todo en Rust, reutilizar lo
que ya existe, poder agregar marcas y, a futuro, marcas de fuera bajo su dirección. El dueño pidió empezar sin más preguntas, respetando
el arnés. Lo que el agente decidió por su cuenta está en «Decisiones por confirmar».

## Qué se quiere
Una persona da una orden desde el celular, elige la marca y recibe un video editado para aprobarlo o corregirlo. No dirige cada etapa.

## Requisitos
1. **[041-R1]** Con `studios:pedir`, una persona pide una producción: marca, modo, orden, formato, duración, material y, si quiere, presupuesto.
   Repetir el pedido con la misma clave devuelve la misma producción y no crea otra.
2. **[041-R2]** Solo se pide y se ve lo de las marcas que la persona puede ver. Otra empresa u otra marca responde 404.
3. **[041-R3]** Cada producción muestra su estado (`pendiente`, `procesando`, `revision`, `lista`, `fallida`, `cancelada`) y su etapa.
4. **[041-R4]** Se registra material de video que ya está en la carpeta de entrada, con su huella. El mismo archivo no se registra dos veces en
   una empresa. Una ruta que sale de la carpeta se rechaza.
5. **[041-R5]** Sin permiso de uso vigente, un material no se envía a la IA ni se monta, aunque el permiso venza después de pedir.
6. **[041-R6]** La transcripción se guarda una sola vez, con sus tiempos por palabra. Si ya existe, no se transcribe de nuevo.
7. **[041-R7]** El agente del modo elegido propone el plan de edición. El servidor lo comprueba: cada corte cae dentro de un material del
   pedido, la duración se cumple con 15 % de tolerancia y el gancho va primero. Un plan que no cumple no se monta.
8. **[041-R8]** El montaje entrega un MP4 real con cortes, formato, subtítulos y audio nivelado. El control de calidad comprueba duración,
   resolución, pista de audio y que el archivo se pueda leer.
9. **[041-R9]** Las correcciones automáticas son dos como máximo y cada producción tiene tope de pasos y de tiempo. Al pasarlos, falla con motivo.
10. **[041-R10]** Con `studios:aprobar`, una persona aprueba o devuelve con una nota. Nada se publica solo. Devolver la pone otra vez en cola.
11. **[041-R11]** Si el servicio se reinicia, una producción a medias se retoma y no se procesa dos veces a la vez.
12. **[041-R12]** Cada marca guarda su perfil creativo: público, voz, paleta, tipografía, ofertas y referencias. El agente lo recibe.
13. **[041-R13]** Cada producción guarda qué skill y qué versión usó. Las skills experimentales no se usan en producción.
14. **[041-R14]** Cada empresa ve solo lo suyo, también en la base. Pedir, cancelar, aprobar y devolver dejan auditoría.

## Modos y agente que escribe el plan
| Modo | Agente | Skill |
|---|---|---|
| `automatico` | Director de producción | `director` |
| `reels` | Editor profesional | `reels` |
| `meta_ads` | Estratega Meta Ads | `meta_ads` |
| `tiktok` | Estratega TikTok | `tiktok` |
| `trailer` | Director cinematográfico | `cine` |
| `testimonio` | Director de testimonios de Escuela Renaser | `testimonio` |

## Fuera de esta spec
DaVinci Resolve, Higgsfield y micronovelas con IA, la sincronización con Drive y los 10 TB, métricas de Meta y TikTok, el instructor y la
PC de edición remota. Cada uno va en su propia spec. La pantalla del CRM va en el repositorio del frontend.
Tampoco entra la corrección de nombres propios en los subtítulos (RENASER, Kelin, Darren, Paraíso RENASER, Arequipa): sería un glosario por
marca dentro del perfil creativo (R12), que el montaje aplicaría al texto de los subtítulos. No va en las skills.

## Decisiones por confirmar con el dueño
**Confirmadas por el dueño el 2026-12-21:** 1, 2, 3, 4, 5 y 10. **Falta su aprobación:** la 11, las skills, antes de encender Studios.
Las demás son técnicas; se le informaron en el #124.

1. El montaje corre en el mismo equipo que el servicio, apagado por defecto (`CRM_STUDIOS_ENCENDIDO`). Así no hace falta una identidad nueva para
   otra PC, que es una decisión de seguridad.
2. El montaje usa FFmpeg. Es lo que está instalado y no pide licencia. El motion avanzado va después.
3. Permisos iniciales: el Administrador, los tres; Marketing, `ver` y `pedir`; Coordinación de marketing, los tres; Gerencia, `ver` y `aprobar`.
4. Las marcas de fuera son otra empresa del CRM: ya quedan separadas por la seguridad por fila.
5. Las tablas del esquema `studios` son nuevas. Están en `docs/bd` desde el 2026-12-21.
6. Encender Studios (`CRM_STUDIOS_ENCENDIDO=true`) exige `CRM_PUENTE_CHATGPT_TOKEN`, además de `CRM_STUDIOS_WHISPER_PYTHON` y
   `CRM_STUDIOS_WHISPER_SCRIPT`: el planificador comparte con el agente de publicaciones el armado del ejecutor de IA, y ese armado
   pide el token del puente. Sin alguna de las tres el servicio no arranca y dice cuál falta. Apagado (por defecto) no pide nada.
7. Cada empresa tiene su carpeta de entrada: `<CRM_STUDIOS_DIR_ENTRADA>/<empresa_id>/`. El material se registra por ruta relativa a
   ella; un archivo inexistente y uno que es de otra empresa responden lo mismo (422), para no revelar qué hay en otra empresa.
8. La clave idempotente del pedido es de la persona: la misma clave de otra persona es otro pedido; la misma clave con otro cuerpo
   (otra marca, orden, duración o materiales) es 409 `clave_reutilizada`; repetir el mismo pedido responde el estado real.
9. Registrar un material lo mide dentro del pedido HTTP, así que `CRM_STUDIOS_TIEMPO_MEDIR_S` nunca pasa del tiempo del pedido
   (`CRM_TIEMPO_PEDIDO_MS`, 10 s por defecto) menos un segundo: un video que no se mide a tiempo se rechaza con un mensaje claro
   (503). Con Studios apagado no se ejecuta FFmpeg y registrar un material responde 503 con el motivo.
10. El video se sirve entero desde memoria: tope de 256 MiB y 2 descargas a la vez. Servirlo por partes (HTTP Range) queda para otra spec.
11. Las cinco skills quedan `aprobada` para probar en local. La aprobación real es del dueño, y Studios sale apagado hasta entonces.
12. La huella es la de los bytes del archivo (SHA-256, igual que `sha256sum`): el mismo archivo no se registra dos veces; el mismo video en otro contenedor o con otros metadatos es otro archivo.
13. El tope de tokens de IA que fija la persona (`presupuesto_tokens`) se aplica en el procesador, antes de cada llamada a la IA: al
    alcanzarlo la producción falla con motivo. No llega al planificador (`Encargo`, de la pieza de montaje, no lo lleva) y no limita
    lo que gasta un solo plan.
14. Entre comprobar que un material está dentro de la carpeta de entrada y abrirlo hay una carrera (un enlace simbólico cambiado en
    medio). Es aceptable solo mientras escriba en la carpeta de entrada el operador del servicio; si la escribe un tercero hay que
    abrir el archivo por descriptor (`openat2`) o copiarlo antes de usarlo.
15. Una base local que ya corrió la 0001 anterior de `studios` (antes de la clave por persona, la marca en `produccion_materiales` y la
    columna `reintentos`) hay que recrearla: esa migración aún no está en main y se editó en su lugar.

## Criterios de éxito
1. `scripts/verificar.sh` en 0.
2. `scripts/e2e.sh` en 0, con una producción que llega de la orden al MP4 aprobado, usando un video de prueba y una IA simulada.
