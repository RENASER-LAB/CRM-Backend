# 028 · Filtro por marca en chats y seguimiento (pieza D de la spec 013)

**Pedido por:** el dueño · **Fecha:** 2026-12-16 · **Estado:** implementada
**Origen:** spec 019 (marcas por persona), «Aclarado» 3: «filtra todo lo que tiene marca: chats, seguimiento (leads y
oportunidades), publicaciones…; cada módulo filtra con la consulta del requisito 2». Publicaciones ya lo hace; esta spec lo
agrega a `conversaciones` (017) y `seguimiento` (018). No cambia la regla de qué marcas ve cada persona (es la de la 019:
Administrador y Gerencia todas; sin marcas asignadas todas; si no, solo las asignadas y activas).

## Requisitos
1. **[028-R1]** Chats, lectura. Las líneas (números), la bandeja, el detalle de un chat y las plantillas solo traen lo cuya
   marca (la de su canal, que es la del número) está entre las marcas visibles de la persona. El chat de una marca que no ve es 404 en el
   detalle.
2. **[028-R2]** Chats, comandos. Tomar, responder, pasar, resolver, anotar, marcar leído y reenviar sobre un chat de
   una marca que la persona no ve dan 404 y no cambian nada.
3. **[028-R3]** Seguimiento, lectura. La bandeja (y sus conteos), el kanban (y sus totales), la ficha, las tareas de hoy, el resumen y el
   rendimiento cuentan solo oportunidades de marcas visibles. La ficha de otra marca es 404.
4. **[028-R4]** Seguimiento, comandos. Mover de etapa, cambiar el asesor, marcar una tarea hecha y registrar una interacción sobre una
   oportunidad de una marca que no ve dan 404. Crear una oportunidad en una marca que no ve da 404 (la marca «no existe» para
   esa persona, igual que al pedir una publicación).
5. **[028-R5]** El filtro va dentro del SQL. Cada consulta recibe las marcas como un parámetro (`marca_id = ANY($n)`; `Todas` es
   sin filtro): no se lee y se descarta en Rust. Las marcas de quien pide
   vienen con su sesión, en el viaje de identidad (`usuarios.membresias_de`, issue #49): quien ve todas (Administrador, Gerencia o sin marcas
   asignadas) no suma ningún viaje; quien tiene marcas asignadas suma 5 (su lectura y las marcas activas de la empresa, que `usuarios` no
   puede leer, ARCH-04).
6. **[028-R6]** (cambia el 2026-12-17) La recepción de mensajes de un contacto no cambia: es por número y no mira las marcas de las personas.
7. **[028-R7]** (decisión del dueño, 2026-12-17; issue #49) Solo se asigna a quien ve la marca. `POST …/conversaciones/{c}/pasar` y
   `PATCH …/oportunidades/{o}/asesor` dan 422 en `a` o `asesor_id` si la persona de destino no ve la marca del número del chat o
   de la oportunidad. `GET …/asesores?chat={c}` lista solo a quienes ven la marca de ese chat (un chat que quien pide no ve, 404);
   sin `chat`, como siempre. Las marcas de todos los asesores se leen en una sola consulta por lote (`ConsultaPersonas::marcas_visibles_de`), sin importar cuántos sean.
8. **[028-R8]** (decisión del dueño, 2026-12-17; issue #49) Cada nota la ve quien ve la marca del chat donde se escribió, no solo
   quien ve al contacto: en el detalle de un chat de la A no salen las notas escritas desde un chat de la B. Quien ve todas las
   marcas (Administrador, Gerencia) las ve todas, y las de un número sin marca las ve cualquiera.

## Decisiones
- **D1 · Un número sin marca lo ve todo el que ve chats.** La marca de un chat es la de su canal (`canales.marca_id`, spec 026; en un
  número de WhatsApp es la misma de su línea, porque crear o editar la línea escribe las dos en una transacción). Admite nulo: un canal
  sin marca no se oculta. Solo se oculta lo que tiene marca y no está entre las visibles.
- **D2 · Plantillas.** Cuelgan de un número, así que se filtran igual que las líneas. Las respuestas rápidas no tienen marca y no se
  filtran. La administración de números y plantillas (`chats:administrar`) es del Administrador, que ve todas.
- **D3 · 404, nunca 403.** Lo de otra marca «no existe» para la persona (no se revela). Crear una oportunidad en una marca que no
  ve también da 404, como `pedir` en publicaciones (019).
- **D4 · Quién decide las marcas.** `kernel::MarcasVisibles::de_actor` y, para una persona, `ConsultaPersonas::marcas_visibles` de
  usuarios (armada en `apps/api` con `personas_con_marcas`, que ya usa publicaciones). Cada módulo tiene su propio puerto
  `LeerMarcasVisibles` y su adaptador por la API pública de usuarios (ARCH-04): no se importan entre módulos.
- **D5 · Comandos de chats.** `cargar` trae la marca del número junto con el chat (sin viaje extra) y el caso de uso la compara con
  `MarcasVisibles::permite`; `marcar_leido`, que no carga el chat, lleva el filtro dentro de su `UPDATE`.
- **D6 · Seguimiento.** Cada puerto recibe `&MarcasVisibles` junto al `Alcance` y lo aplica dentro del mismo SQL (`marcas_sql!`). (La API del bot, que usaba `Todas`, se retiró el 2026-12-17.)

## Escenarios (aceptación)
1. **[028-A1]** Dada Ana (Marketing) con solo la marca A y números de las marcas A y B, cuando lista los números, entonces ve solo el de A.
2. **[028-A2]** Dados chats de A y de B, cuando Ana lista la bandeja, entonces solo ve los de A (también con `linea` de B: vacía).
3. **[028-A3]** Cuando Ana abre el chat de B, entonces 404; el de A, 200.
4. **[028-A4]** Cuando Ana intenta tomar, responder, pasar, resolver, anotar, marcar leído o reenviar sobre el chat de B, entonces 404 y el chat no cambia.
5. **[028-A5]** Gerencia, y quien no tiene marcas asignadas, ven los dos números y los dos chats.
6. **[028-A6]** Un número sin marca lo ve Ana.
7. **[028-A7]** Dadas oportunidades de A y de B, cuando Ana abre la bandeja, el kanban, las tareas de hoy, el resumen y el rendimiento, entonces solo cuentan las de A.
8. **[028-A8]** Cuando Ana pide la ficha, mueve la etapa, cambia el asesor, marca la tarea o registra una interacción de una oportunidad de B, entonces 404 y no cambia nada.
9. **[028-A9]** Cuando Ana crea una oportunidad en la marca B, entonces 404; en la A, 201.
10. **[028-A10]** Gerencia ve y mueve las dos marcas.
11. **[028-A11]** Dada Ana con solo la marca A, cuando le pasan un chat de B (o le cambian el asesor de una oportunidad de B), entonces 422
    en `a` (o `asesor_id`) y nada cambia; `GET …/asesores?chat=` del chat de B no la trae y el de un chat de A sí.
12. **[028-A12]** Dado un contacto con chats en A y en B y una nota escrita desde cada uno, cuando Ana (solo A) abre el chat de A, entonces
    ve solo la nota de A; Gerencia ve las dos en cualquiera de los dos chats.

## Criterios de éxito
1. `scripts/verificar.sh` en 0, con las pruebas de seguridad que fallan a propósito si se quita el filtro.
2. `scripts/e2e.sh` en 0 con los casos de la marca (chats y seguimiento).
3. Los topes de `apps/api/tests/sentencias.rs` medidos: cada ruta de chats y seguimiento suma las 4 sentencias de leer las marcas.
