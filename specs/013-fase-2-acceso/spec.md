# Spec 013 · Fase 2: acceso completo

**Estado:** aprobada por el dueño el 2026-12-15 (artifact «Plan fase 2: acceso completo»,
https://claude.ai/artifact/Q4npbJgqngsvaw9eJWhcii). **Rama:** `feature/fase-2-acceso`, una por pieza.

## Qué y por qué
El acceso queda completo: permisos por rol que el Administrador ajusta, invitaciones por correo, auditoría de quién hizo
qué (también lo que pide la IA) y marcas por persona. Con esto la pantalla Administrador → Usuarios del frontend deja
los datos de prueba (`../crm-prototipo/src/modulos/administracion/equipo.ts`: invitar, estados, reenviar).

## Decisiones del dueño (2026-12-15)
- **D1:** solo los 5 roles base; el Administrador ajusta sus permisos, salvo los del rol Administrador (la empresa nunca
  queda sin quien la maneje). No hay roles propios.
- **D2:** para una cuenta con contraseña, el backend la crea en Keycloak con una cuenta de servicio de permiso mínimo
  (solo manejar usuarios del realm «crm») y Keycloak le manda el correo para poner su contraseña y su segundo factor.
  Quien entra con Google solo acepta la invitación.
- **D3:** cada módulo tiene su propia tabla de auditoría en su esquema y la escribe en la MISMA transacción que el cambio
  (ARCH-04); la expone por su API y `apps/api` las junta por fecha.
- **D4:** ven la auditoría el Administrador de su empresa y admin-plataforma.
- **La IA no ejecuta:** pide con tool calling; el sistema ejecuta por el mismo caso de uso que una persona, con los
  permisos de quien la activó, y deja la huella en la auditoría con la IA como quien lo pidió (arquitectura §5).
- Sale del diseño la tabla `sesiones`: las sesiones son de Keycloak.

## Forma común de la auditoría (la usan todos los módulos, también `ia` y `publicaciones`)
Tabla `<esquema>.auditoria` en cada módulo, con esta forma exacta:

| Columna | Tipo | Qué es |
|---|---|---|
| `id` | `uuid` (uuidv7) | |
| `empresa_id` | `uuid` | Seguridad por fila `por_empresa`, como el resto |
| `actor_tipo` | `text` ∈ `equipo`, `ia`, `sistema` | Quién originó el cambio |
| `usuario_id` | `uuid` nulo | La persona: la que actuó, o en nombre de quien pidió la IA |
| `accion` | `text` | Verbo del caso de uso: `crear`, `editar`, `suspender`, `cambiar_rol`, `invitar`… |
| `entidad` | `text` | `empresa`, `membresia`, `rol`, `invitacion`, `marca`, `publicacion`… |
| `entidad_id` | `uuid` nulo | |
| `cambios` | `jsonb` nulo | `{"antes": …, "despues": …}` solo con los campos que cambiaron; nunca secretos ni tokens |
| `herramienta` | `text` nulo | Solo si `actor_tipo = ia`: la herramienta que pidió |
| `resultado` | `text` ∈ `hecho`, `negado` | Las negaciones de lo que pide la IA también quedan |
| `id_pedido` | `text` nulo | El `x-request-id`, para cruzar con las trazas |
| `creado_en` | `timestamptz` | |

- La app solo hace `INSERT` y `SELECT` (sin `UPDATE` ni `DELETE`): la auditoría nunca se corrige.
- El tipo Rust común (`kernel::EventoAuditoria`) y el puerto de cada módulo se definen en la pieza C; cada módulo
  implementa su `INSERT` en su adaptador de salida, dentro de la transacción del caso de uso.

## Piezas (una rama y un PR cada una)
| Pieza | Qué | Depende de |
|---|---|---|
| **A · Permisos** | `permisos` (catálogo global fijo) y `rol_permisos` por empresa; los 5 roles base nacen con sus permisos; `kernel::Actor` lleva los permisos de cada membresía y las reglas preguntan por permiso | `main` |
| **B · Invitaciones** | `invitaciones` (token como hash, vence, estados), correo por `EncolarAviso`, alta en Keycloak por su API de administración (D2), aceptar | A, notificaciones (#14), opciones de ingreso (#15) |
| **C · Auditoría** | forma común, tabla en `empresas` y `usuarios`, consulta unida en `apps/api` | A |
| **D · Marcas por persona** | `membresia_marcas` (ABAC) en `usuarios` | marcas del agente de publicaciones, fusionadas |

## Requisitos y escenarios de aceptación
1. **[013-R1]** El catálogo de permisos es global y fijo; `GET /v1/permisos` lo lista a cualquier persona con sesión.
2. **[013-R2]** Cada empresa nace con sus 5 roles base y sus permisos iniciales, que reproducen las reglas de hoy (solo el
   Administrador maneja personas y marcas; todo miembro activo ve).
3. **[013-R3]** El Administrador cambia los permisos de Gerencia, Marketing, Coordinación de marketing y Atención al
   cliente con `PUT …/roles/{r}/permisos` y control de versión; nunca los del rol Administrador (403 o 422).
4. **[013-R4]** Toda regla de acceso pregunta por un permiso, no por el nombre del rol, y deja la negación en las trazas
   con `Acceso::registrar`; lo ajeno sigue siendo 404.
5. **[013-R5]** El Administrador (permiso `invitaciones:manejar`) invita por correo con un rol y dice si la persona entrará con
   contraseña o con Google; la persona recibe el correo (Mailpit en local) con un enlace de un solo uso que vence a los 7 días
   (es la decisión 1 de `plan.md`, «Decisiones por confirmar», todavía sin respuesta del dueño); el token se guarda solo como hash y la invitación queda en `usuarios.invitaciones`, con su fila de
   auditoría en la misma transacción. Quien no tiene el permiso recibe 403, y una empresa ajena, 404. `GET …/invitaciones` lista las
   pendientes.
6. **[013-R6]** Reenviar crea un token nuevo, deja sin efecto el anterior y vuelve a mandar el correo; anular deja la invitación
   anulada sin borrarla, y un enlace anulado ya no sirve. Las dos acciones dejan su fila de auditoría.
7. **[013-R7]** Aceptar con el token, ya con sesión de Keycloak y el MISMO correo verificado, crea la membresía activa con
   el rol de la invitación; un token vencido, anulado, usado o de otro correo da el mismo error, sin revelar por qué.
8. **[013-R8]** Una cuenta con contraseña invitada se crea en Keycloak con una cuenta de servicio de permiso mínimo y queda
   obligada a poner contraseña y segundo factor (Keycloak le manda el correo); la cuenta de servicio no puede nada más que
   manejar usuarios del realm. Quien entra con Google no recibe cuenta: solo acepta la invitación.
9. **[013-R9]** Cada cambio de empresas y usuarios deja su fila de auditoría en la misma transacción; si el cambio falla,
   no queda fila, y si la fila falla, el cambio no se guarda.
10. **[013-R10]** `GET /v1/empresas/{e}/auditoria` lista por páginas lo de esa empresa para el Administrador y
    admin-plataforma; para los demás, 403 (o 404 si es ajena).
11. **[013-R11]** Lo que pide la IA queda con `actor_tipo = ia`, la herramienta, la persona en cuyo nombre se pidió y si se
    hizo o se negó.
12. *(pendiente: pieza D, spec 019)* 013-R12: El Administrador asigna marcas a una persona; quien tiene marcas asignadas solo ve lo de esas marcas.
13. **[013-R13]** Solo un Administrador activo de la empresa, o admin-plataforma, puede DAR o QUITAR el rol de Administrador, en cuatro
    acciones: invitar, reenviar una invitación con ese rol, agregar una persona y cambiarle el rol (hacia Administrador y desde
    Administrador); y solo ellos pueden SUSPENDER o REACTIVAR a un Administrador (decisión del dueño del 2026-12-17): seis acciones,
    una sola regla. Quien solo tiene
    `personas:manejar` o `invitaciones:manejar` maneja los demás roles y a las demás personas; si toca el de Administrador (o a
    uno), 403 `solo_administrador` y no se guarda nada (ni correo ni cuenta de Keycloak). La regla es una sola (`Facultad::puede_cambiar_rol`, en `usuarios-domain`) y se comprueba contra
    el rol vigente en la misma transacción que escribe (issue #45, decisión del dueño del 2026-12-16).
14. **[013-R14]** Topes contra el abuso del correo (decisión del dueño, 2026-12-16): una invitación se manda como máximo 5 veces (el
    primer envío cuenta), con al menos 1 minuto entre dos envíos, y una empresa crea como máximo 50 invitaciones en 24 horas. Se
    hacen cumplir en la base, dentro de la misma transacción, y aguantan pedidos simultáneos. Al pasarse, 429 con un código propio
    (`demasiados_envios`, `envio_muy_reciente`, `demasiadas_invitaciones`) y no se manda correo ni se llama a Keycloak. La hora sale
    del `Reloj` del caso de uso, no del dominio.

15. **[013-R15]** Nadie se cambia el rol ni se suspende a sí mismo, tampoco el Administrador: 403 `no_sobre_si_mismo` (admin-plataforma
    no es miembro y actúa siempre sobre otros). Y la empresa nunca se queda sin un Administrador activo: degradar o suspender al
    último da 409 `ultimo_administrador` y no cambia nada. Se cuenta dentro de la transacción que escribe, detrás de un candado por
    empresa, así que dos Administradores que se suspenden entre ellos a la vez no dejan la empresa sin ninguno.
16. **[013-R16]** Cuando un Administrador activo deja de serlo (lo degradan o lo suspenden), sus invitaciones PENDIENTES con rol de
    Administrador se anulan en la misma transacción, cada una con su fila de auditoría (`anular`); las de otros roles y las de otros
    Administradores siguen como estaban.

## Terminado
Por pieza: `scripts/verificar.sh` en 0 (aceptación con estos ids, pruebas de seguridad demostradas fallando, `cargo audit`
y `cargo deny`) y `scripts/e2e.sh` en 0, con revisor de otro modelo y verificador independiente. Las rutas nuevas entran
al contrato OpenAPI y al escaneo de ZAP cuando el #9 esté en `main`.
