# 012 · Agente de publicaciones (lo que hoy hace n8n, en Rust)

**Pedido por:** el dueño · **Fecha:** 2026-12-15 · **Estado:** aclarada

## Qué y por qué
Hoy las publicaciones de Escuela Renaser, Renaser Consulting y Kellin Merma las genera y publica un sistema en n8n
(`~/Documentos/N8NPublicaciones`): 57 workflows que genera un solo script de 7954 líneas, con dos servicios Node aparte
(`chatgpt` y `render`). El dueño pidió:
1. **Primero analizar** ese sistema para optimizarlo y mejorarlo, cumpliendo lo especificado y que funcione.
2. Pasarlo al CRM como **un agente**: «un agente es modelo + arnés que sepa proceder».
3. Vincular la base del CRM ya aprobada (`docs/bd/`) con la **cuenta de ChatGPT** de la empresa para generar imágenes.
4. La decisión de crear el agente se presenta en un artifact y se aprueba antes de cualquier código.

## Lo que hay hoy (análisis, 2026-12-15)
Fuente: lectura de `N8NPublicaciones` (README, specs 001-010, `db/`, `chatgpt/`, `render/`, `scripts/build_workflows.py`).
- Flujo: referencias y tendencias → investigación en la biblioteca → redacción (post, carrusel, flyer) → imagen y QA
  visual → aprobación (regla SQL o bandeja) → publicación por plataforma con estados e idempotencia → métricas →
  aprendizaje y atribución.
- Imágenes con la cuenta: `chatgpt/images.cjs` llama a `chatgpt.com/backend-api/codex/images/*` con una sesión de
  Codex (client_id del CLI de Codex). El propio README lo llama «ruta de compatibilidad que puede cambiar».
- Texto con la cuenta: «Sign in with ChatGPT» oficial hacia `api.openai.com/v1/responses` (`chatgpt/responses.cjs`).
- Deuda comprobada: 6 caminos de diseño solapados (WF-06B/D/F/P/T/R) y 2 entradas «legado»; 66 prompts en disco y 14
  activos; el costo con la cuenta se registra en 0; el 429 de cuota no se reintenta; credenciales en claro con 0644;
  el token de Meta viaja en la URL; los videos pasan en base64 por n8n; WF-22 se llama a sí mismo por HTTP; los e2e
  gastan cuota real y no hay CI.

## Lo que ofrece el stack (documentación oficial, versión instalada)
- `rig-core` **0.47.2** es la última estable (`cargo info rig-core@0.47`; la 0.48 es `rc`).
- `rig_core::providers::chatgpt`: usa la suscripción de ChatGPT **para texto** (backend `chatgpt.com/backend-api/codex`,
  `client/chatgpt_models.rs`). https://docs.rs/rig-core/0.47.2
- Imágenes en Rig: solo `providers::openai::image_generation`, con **clave de API** (`/images/generations`). Rig no
  genera imágenes con la suscripción.
- `rig_core::providers::deepseek`: incluido (el chatbot va con DeepSeek, decidido el 2026-12-15).

## Alcance (propuesto, por aprobar)
Entra: el agente que produce una publicación de punta a punta para una marca y la deja **por aprobar** en el CRM,
usando las tablas aprobadas `publicaciones`, `publicacion_laminas`, `publicacion_hashtags`, `publicacion_revisiones`,
`conexiones_ia`, `ia_rutas`, `ia_trabajos`, `ia_ejecuciones` e `ia_llamadas`.
Queda fuera de esta spec: publicar en Meta y TikTok, métricas, atribución y tendencias (van en specs siguientes).

## Requisitos
1. Un pedido de publicación (marca, formato, tema o referencia) crea un `ia_trabajos` sin duplicarse si se reintenta.
2. El agente ejecuta los pasos del trabajo con un modelo de Rig según `ia_rutas` (por empresa o marca) y deja cada
   paso en `ia_ejecuciones` y cada llamada en `ia_llamadas`, con su consumo aunque sea de la suscripción.
3. Las herramientas del agente son pocas y con contrato JSON validado: investigar la biblioteca (con la cita literal),
   redactar, generar o editar imagen, y revisar la imagen con un juez distinto del que la generó.
4. Los pasos que no necesitan IA (armar el caption, normalizar hashtags, plantillas, guardar archivos, compuertas de
   aprobación) son código determinista, no herramientas del modelo.
5. La imagen se pide a través de un puerto `GenerarImagen`. Su adaptador usa la conexión de `conexiones_ia` de la
   empresa: la cuenta de ChatGPT (puente) o la clave de API, según decida el dueño.
6. Cada trabajo tiene un tope de pasos, de tiempo y de imágenes; al pasarlo se detiene y queda en error con su motivo.
7. Si se acaba el cupo de la cuenta, el trabajo queda en espera hasta que se renueve, sin gastar, y avisa a
   Coordinación; nunca reintenta sin límite ni pasa solo a la clave de pago.
8. El resultado queda en `publicaciones` con estado `por_aprobar` y sus láminas en orden. El agente no aprueba ni publica.
9. Una empresa no ve ni usa los trabajos, conexiones ni publicaciones de otra.
10. Ningún secreto (token de la cuenta, claves) se guarda en la base ni sale en trazas.

## Criterios de éxito
1. `scripts/verificar.sh` en 0.
2. Pruebas del agente con un modelo doble (sin gastar cuota): cada herramienta, cada tope y cada camino que debe fallar.
3. E2E local: un pedido real produce una publicación `por_aprobar` con sus láminas, usando una cuenta de prueba que el
   dueño autorice antes (regla: nada solo-real sin preguntar).
4. `revisor` y `verificador` en «ok».

## Aclarado (respuestas del dueño, 2026-12-15)
Decisión presentada en el artifact «Agente de publicaciones» (https://claude.ai/artifact/QHuRssqfHGVdvvH2cdxWTe).
1. **Se crea el agente** en Rust con Rig, como módulo `publicaciones` del monolito. Sus crates se muestran en el plan
   antes de crearlos.
2. **Imágenes:** con la suscripción de ChatGPT de la empresa a través del puente `chatgpt/` (servicio aparte); la clave
   de API queda guardada en `conexiones_ia` y **apagada** como respaldo. El texto va con la suscripción por
   `rig_core::providers::chatgpt`.
3. **Cupo agotado:** el trabajo espera a que se renueve, sin gastar, y avisa a Coordinación (ajusta el requisito 7).
4. **`render` sigue como servicio aparte y mejorado:** el agente lo llama por HTTP con `reqwest` (ya aprobado), con
   tiempo máximo y un semáforo de pedidos a la vez (ARCH-07); imágenes y videos van por URL de almacenamiento, no en
   base64; `render` expone salud y listo; n8n deja de llamarlo cuando el agente lo reemplace.
5. **`rig-core` 0.47.2** estable entra al stack, con sus `features` por defecto.
6. **Formatos:** los tres (carrusel, post y flyer) entran en esta spec. El orden de trabajo lo propone el plan.
7. **Hashtags:** los decide cada cliente; el tope por marca y red es configurable, no fijo en el código.
8. **Base:** la rama sale de `feature/notificaciones` para reutilizar login, CQRS, `Actor` y notificaciones.
9. **Marcas:** solo el Administrador las crea, edita, archiva y activa; verlas, todo miembro activo de la empresa.
10. **Topes por cliente:** `reglas_red` va por marca, red **y formato** (como hoy en n8n, donde el flyer usa otros topes).
11. **Flyer:** una publicación con dos láminas: la 1 en 4:5 (feed) y la 2 en 9:16 (historia); la publicación es retrato.
12. **Hashtag de la marca:** columna opcional `hashtag` en `marcas`, que edita el Administrador; va primero.
13. **base64 0.23.1** aprobado como dependencia directa, solo en `ia-outbound`.
14. **Quién pide publicaciones:** Marketing, Coordinación de marketing, Gerencia y Administrador piden al agente y ven las
    que quedan por aprobar; Atención al cliente no. Aprobar es de Coordinación (otra spec).
15. **base64** también en el adaptador de `render` (`publicaciones-outbound`), misma versión 0.23.1.
16. **Clave de plantilla de `render`:** columna opcional `plantilla_render` en `marcas` (ej. `escuela_renaser`); sin ella, la
    marca no usa plantillas y va solo con imagen de IA.
17. **Topes de Renaser:** los de n8n, cargados como datos (no migración): carrusel e imagen IG 10/2200, FB 15/5000, TikTok
    5/4000; flyer IG 5, FB 3, TikTok 5 (mismos caracteres). Después los cambia el cliente.
18. **QA que no pasa tras el reintento:** se entrega por aprobar CON AVISO visible para Coordinación (no se descarta). Los
    avisos (de QA y los blandos: caption largo, promesa prohibida, datos por completar…) se guardan con la publicación.
19. **Red por defecto del pedido:** Instagram, si quien pide no la indica.
20. **Aviso a Coordinación** por cupo agotado o sesión vencida: lo suma la sesión «crm backend» a notificaciones; mientras,
    queda en trazas y en el estado del trabajo.
21. **`rig-agent` se quita:** el arnés vive en application y el texto sale con `rig-core`.
22. **Biblioteca, como n8n:** la búsqueda usa cualquiera de las palabras (OR) ordenada por relevancia; una fuente usada
    deja de servir solo para esa marca; como máximo 2 fragmentos por fuente en cada búsqueda.
23. **Licencia CDLA-Permissive-2.0** aprobada solo para `webpki-root-certs` (llega por Rig), como excepción en `deny.toml`.
24. **Biblioteca desde cero (dueño, 2026-12-16):** no se importa nada de n8n; la biblioteca empieza vacía y se llenará
    desde el CRM (subir documentos, spec aparte). Se quita el script de importación. Esto reemplaza la parte de
    «importar» de la decisión P5 del plan.
25. **Carrusel sin fuentes:** si la biblioteca no trae fuentes, el agente redacta solo con tema y brief, sin cita literal,
    y lo entrega por aprobar con el aviso «sin fuente de la biblioteca».
26. **Modelos de Renaser:** texto y juez con `gpt-6.2-sol` (el modelo por defecto de Rig 0.47.2); imágenes con
    `gpt-image-2` por el puente. Se cargan como datos en `ia_rutas` (se cambian sin tocar código).
27. **Prueba con la cuenta real de ChatGPT:** autorizada para después de aprobar el PR, en local, un carrusel, sin publicar.
28. **Mejoras de `render`** (URL en vez de base64, salud y listo): spec aparte, después.
29. Crates aprobados para el plan: `rig-agent` y `rig-reqwest` 0.47.2 (reqwest 0.13 junto a la 0.12.28). Ver `plan.md`.
