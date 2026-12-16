# 020 · Plan técnico de la fase 5

**Estado:** aprobado por el dueño el 2026-12-16 (artifact https://claude.ai/artifact/DnWVCUAuegBKpNk21aJGDR). Sin código
hasta que contactos y seguimiento estén en main (decisión 8). Permisos: al final de `kernel::Permiso`; su catálogo en usuarios 0011.

## 1. Fuentes
- Diseño aprobado: `docs/bd/modelo.txt` y `bd.sql`:
  - productos (S:277), eventos (S:292), fechas_evento (S:300), inscripciones (S:313), lista_espera (S:333);
  - recordatorios (S:345), recordatorio_envios (S:356), pedidos (S:363), pedido_items (S:375);
  - enlaces_pago (S:387), pagos (S:399), reembolsos (S:416);
  - índices en S:1113-1134.
- Pantallas y reglas probadas del frontend: `src/modulos/{eventos,pagos}`, `reglas.ts` (7 pruebas), specs 002 y 008 de
  `crm-prototipo`.
- Dependencias (de la sesión «crm backend», sin fusionar): `contactos` (fase 3, #25), `seguimiento` (fase 4: leads y
  oportunidades) y `conversaciones` (fase 3: plantillas y mensajes). Ya existentes: `empresas.marcas`, `archivos`, `usuarios`.

## 2. Módulos y tablas (decisión 5)
| Módulo (esquema) | Tablas | Depende de |
|---|---|---|
| `ventas` | productos, pedidos, pedido_items, enlaces_pago, pagos, reembolsos, auditoria | empresas (marcas), contactos, seguimiento (oportunidades), archivos (captura) |
| `eventos` | eventos, fechas_evento, inscripciones, lista_espera, recordatorios, recordatorio_envios, auditoria | ventas (producto, ítem del pedido), contactos, seguimiento (leads), conversaciones (plantillas, mensajes) |
FK entre módulos solo a tablas con `UNIQUE (empresa_id, id)`, compuestas con `empresa_id` (como hizo publicaciones);
la lectura entre módulos, por su API pública (ARCH-04). Orden de migraciones: … contactos, seguimiento, ventas, eventos.
Al existir `productos`, seguimiento agrega sus FK pendientes (su migración lo anuncia): se coordina con la sesión «crm backend».

**CHECK que se suman al diseño** (sin cambiar su forma; se anotan en cada migración):
- `moneda IN ('PEN','USD')` (el comentario del diseño lo dice);
- `cantidad > 0`;
- `descuento <= precio_unitario * cantidad`;
- `termina_en > inicia_en`;
- `porcentaje_separacion BETWEEN 0 AND 100`;
- `ofrecido_hasta > ofrecido_en`;
- `reembolsos.monto > 0`.
Un reembolso no pasa del pago: lo hace cumplir el dominio y se prueba en la transacción.
Aprobación del reembolso (decisión 4): `reembolsos` suma `aprobado_por` y `aprobado_en` (nulos hasta aprobar). Es una
diferencia con el diseño y queda anotada.

## 3. Reglas (dominio, deterministas; portadas del frontend con sus casos)
- **Pagado** = Σ pagos aprobados (los de la pasarela, cuando exista, entran aprobados; las capturas, al validarse).
- **Saldo** = máx(0, total − pagado). El total es Σ (precio_unitario × cantidad − descuento) de los ítems.
- **Estado del cobro:**
  - pagado si pagado ≥ total;
  - parcial si pagado ≥ separación (`porcentaje_separacion`), y entonces no vence;
  - vencido si ya pasó `limite_pago`;
  - pendiente en otro caso.
- **Etapa de cobranza:** por enviar | enlace enviado | parcial | vencido | cobrado.
- **Excepciones:**
  - duplicado: dos pagos iguales que juntos pasan el total; se devuelve uno con un reembolso;
  - monto distinto: lo pagado no es ni el total ni la separación; se pide la diferencia con un enlace.
- **Transiciones (decisión 7):**
  - pedido: abierto → confirmado (al llegar a la separación) → anulado;
  - pago: por_revisar → aprobado | rechazado;
  - inscripción: registrada → confirmada (primer pago aprobado, o al instante si es gratis) → cancelada.
  - «Pago aprobado confirma la inscripción» va en la misma transacción, por la API de eventos.
- **Código de entrada:** `PREFIJO-0001`, normalizado («tal 1» → «TAL-0001»), único global como en el diseño. En la
  puerta se busca por código, DNI, últimos dígitos del teléfono o nombre (desde contactos).
- **Check-in:** «pasa», «debe» (pasa y se le cobra ahí) o «ya ingresó». Es idempotente y se puede deshacer (`llegada_en`).
- **Cupos libres** = cupos − Σ(1 + acompañantes) de las inscripciones no canceladas − ofertas vigentes. Vacío = sin límite.
- **Lista de espera:**
  - se ofrece al más antiguo sin oferta y solo si hay cupo libre;
  - la oferta dura 12 horas (decisión 6); vencida, pasa al siguiente con un trabajo supervisado (patrón de
    notificaciones).
- **Grupo de WhatsApp:** para quien pagó todo y aún no está (`en_grupo_en`).
- **Recordatorios:** un evento nuevo nace con 3: confirmación, 24 h antes con el QR y 2 h antes.
  - Se programan por fecha y se registra cada envío.
  - El envío real lo hace el módulo de chats cuando exista, sin WhatsApp real hasta su visto bueno (decisión 3).

## 4. API (bajo `/v1/empresas/{empresa_id}`, con sesión, Actor y 404 para lo ajeno)
| Pantalla | Rutas |
|---|---|
| Eventos (Gerencia) | `GET eventos?periodo=proximos\|realizados` (vista simple del frontend con embudo y recordatorios), `GET eventos/resumen`, `POST eventos` (crea producto + evento + fecha + 3 recordatorios), `PATCH eventos/{id}`, `POST eventos/{id}/fechas` |
| Productos | `GET/POST productos`, `PATCH productos/{id}` (estado borrador → a_la_venta → cerrado) |
| Pagos: Por evento | `GET eventos/{id}/inscripciones` (con pagos, saldo, estado y etapa), `GET eventos/{id}/lista-espera`, `POST eventos/{id}/lista-espera/ofrecer`, `POST eventos/{id}/grupo` |
| Pagos: Automáticos y Cobranza | `GET pagos/excepciones`, `GET pagos/confirmados`, `GET cobranza` |
| Inscribir y cobrar | `POST inscripciones` (contacto, fecha, acompañantes; crea el pedido si no es gratis), `POST pedidos/{id}/enlaces` (monto total, saldo o diferencia; manual), `POST pedidos/{id}/pagos` (captura subida a archivos), `POST pagos/{id}/revision` (validar o rechazar), `POST pagos/{id}/reembolsos`, `POST reembolsos/{id}/aprobacion` |
| Check-in | `POST eventos/{id}/check-in` con `{codigo}`, `GET eventos/{id}/puerta?buscar=…`, `POST/DELETE inscripciones/{id}/llegada` |
Cada ruta nueva entra al contrato OpenAPI (#9) y a los topes de `sentencias.rs`.

## 5. Permisos (decisión 4), como códigos de la fase 2
Propuestos (los crea la sesión «crm backend» en su enum `Permiso`, para no duplicar):
- `productos:manejar` y `eventos:manejar`: Gerencia y Administrador.
- `eventos:ver`: los 5 roles.
- `inscripciones:manejar`, `pagos:validar` y `checkin:registrar`: Atención al cliente y Administrador.
- `reembolsos:registrar`: Atención al cliente y Administrador.
- `reembolsos:aprobar`: Gerencia y Administrador.

## 6. Pruebas (cinco tipos, `arquitectura.md` §7)
- Dominio: las 7 reglas del frontend con sus casos, más transiciones y CHECK.
- Casos de uso con dobles.
- Integración con PostgreSQL 18: RLS de cada tabla, también rota a propósito, y privilegios mínimos.
- HTTP por ruta, con permisos (403) y lo ajeno (404).
- E2E: crear evento, inscribir, subir captura y validar (confirma la inscripción), duplicado con reembolso aprobado,
  lista de espera con oferta vencida, y check-in con deuda y deshacer. Todo en local, sin pasarela ni WhatsApp real.

## 7. Fuera de esta fase (anotado)
- Pasarela real (Niubiz, Hotmart, webhooks y conciliación).
- Envío real de recordatorios por WhatsApp.
- Landing pública de inscripción.
- Comprobantes electrónicos (SUNAT).
- Cupones.
