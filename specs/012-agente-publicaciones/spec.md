# 012 · Agente de publicaciones (lo que hoy hace n8n, en Rust)

**Pedido por:** el dueño · **Fecha:** 2026-12-15 · **Estado:** especificada (falta aclarar)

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
7. Si se acaba el cupo de la cuenta, el trabajo espera o cambia de conexión según decida el dueño; nunca reintenta sin
   límite.
8. El resultado queda en `publicaciones` con estado `por_aprobar` y sus láminas en orden. El agente no aprueba ni publica.
9. Una empresa no ve ni usa los trabajos, conexiones ni publicaciones de otra.
10. Ningún secreto (token de la cuenta, claves) se guarda en la base ni sale en trazas.

## Criterios de éxito
1. `scripts/verificar.sh` en 0.
2. Pruebas del agente con un modelo doble (sin gastar cuota): cada herramienta, cada tope y cada camino que debe fallar.
3. E2E local: un pedido real produce una publicación `por_aprobar` con sus láminas, usando una cuenta de prueba que el
   dueño autorice antes (regla: nada solo-real sin preguntar).
4. `revisor` y `verificador` en «ok».

## Por aclarar con el dueño
1. ¿Se aprueba crear el agente en Rust con Rig, como módulo `publicaciones` del monolito? (ver el artifact)
2. Imágenes con la suscripción: ¿se mantiene el puente `chatgpt/` (Node) como servicio aparte, o se usa la clave de API
   con Rig y se elimina el puente?
3. Al acabarse el cupo: ¿esperar o pasar a la clave de pago?
4. ¿`render` (Chromium y ffmpeg) sigue como servicio aparte que el agente llama por HTTP?
5. ¿Se adopta `rig-core` 0.47.2 (estable) como versión del stack?
6. Primer formato a migrar: carrusel, post o flyer.
