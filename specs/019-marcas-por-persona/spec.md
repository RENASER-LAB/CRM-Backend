# 019 · Marcas por persona (pieza D de la spec 013)

**Pedido por:** el dueño (pieza D de la spec 013, por la sesión «crm backend») · **Fecha:** 2026-12-16 · **Estado:** implementada
**Origen:** spec 013 (fase 2, acceso), «Piezas» D y requisito **013-R12**: «El Administrador asigna marcas a una persona;
quien tiene marcas asignadas solo ve lo de esas marcas». Va en `usuarios` (013, tabla de piezas) con `membresia_marcas` de
`docs/bd/modelo.txt:32-34` (ABAC). Hereda D1-D4 de la 013 (roles base, auditoría en la misma transacción, la ven el
Administrador y admin-plataforma).

## Requisitos
1. **[019-R1]** El Administrador asigna o quita marcas a una persona de su empresa (solo marcas de esa empresa). La asignación queda en
   la auditoría de usuarios con la forma común.
2. **[019-R2]** Una consulta pública «marcas que ve esta persona en esta empresa» que usan los demás módulos para filtrar.
3. **[019-R3]** Cada empresa ve solo lo suyo (RLS); otra empresa = 404.

## Aclarado (respuestas del dueño, 2026-12-16)
1. **Sin marcas asignadas ve todas.** Asignar sirve para restringir; nada cambia para las empresas existentes.
2. **Administrador y Gerencia siempre ven todas.** La restricción aplica a Marketing, Coordinación de marketing y Atención
   al cliente.
3. **Filtra todo lo que tiene marca:** chats, seguimiento (leads y oportunidades), publicaciones y, después, eventos y
   ventas por la marca del producto. Cada módulo filtra con la consulta del requisito 2.
4. **Orden:** el plan se aprueba ahora; el código empieza cuando el #19 (permisos) y el #22 (marcas) estén en main.
5. **El trabajador de publicaciones no vuelve a comprobar las marcas** (decisión del agente principal, 2026-12-16): al pedir se
   comprueba que la persona vea la marca, y el trabajador ya vuelve a comprobar el permiso de pedir. Si el Administrador le
   quita la marca a la persona entre el pedido y la producción, la publicación se produce igual.
6. **Las marcas archivadas se ignoran** (decisión del dueño, 2026-12-16): `marcas_visibles` devuelve solo las asignadas que
   siguen activas, que lee de `empresas-api` (`ConsultaMarcas::marcas_activas`), nunca de la tabla de empresas. Si todas las
   asignadas están archivadas, no ve ninguna (`Solo([])`) hasta que el Administrador le asigne otra: no vuelve a ver todas.
   Lo asignado se sigue leyendo en `GET …/marcas` para poder quitarlo.

## Limitaciones conocidas
- Entre comprobar que las marcas están activas y guardarlas, otra persona puede archivar una (la base solo impide las de otra
  empresa): queda asignada una marca archivada, que `marcas_visibles` ya ignora (Aclarado 6).
- El servicio de consultas de usuarios, sin `con_marcas`, no tiene marcas activas y quien tiene marcas asignadas no ve ninguna
  (se niega por defecto); `crm_api::marcas_visibles_de_usuarios` arma el que sí las tiene.

## Criterios de éxito
1. `scripts/verificar.sh` en 0 (dominio, casos de uso, PostgreSQL 18 con RLS rota a propósito).
2. `scripts/e2e.sh` en 0: asignar marcas a una persona de Marketing y comprobar que deja de ver la otra marca en
   publicaciones; Gerencia sigue viendo todo.
3. Revisión con otro modelo y verificador independiente en «ok».
