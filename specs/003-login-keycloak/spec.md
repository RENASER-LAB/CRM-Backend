# Especificación: Login con Keycloak y permisos

**Rama**: `feature/login-keycloak`

**Creada**: 2026-12-15

**Estado**: Aclarada

## Aclaraciones

### Sesión 2026-12-15
- P: ¿El enlace por correo exige correo verificado? → R: Sí, solo verificado.
- P: ¿Quién agrega al primer Administrador de una empresa nueva? → R: admin-plataforma, que maneja a las personas de
  cualquier empresa.
- P: ¿Las personas de una empresa suspendida ven sus datos? → R: No, se les niega todo.

**Pedido**: el dueño pidió el login con Keycloak y los permisos por rol antes de seguir con más módulos. Decisiones ya
tomadas por él el 2026-12-15: Keycloak es el proveedor de identidad; cada token se valida preguntándole a Keycloak;
solo quien tiene el rol «admin-plataforma» crea empresas y ve todas; dentro de una empresa solo el Administrador maneja
a las personas.

## Escenarios y pruebas *(obligatorio)*

### Historia 1 - Solo entra quien tiene sesión (Prioridad: P1)

Hoy cualquiera que llegue al servicio puede crear empresas o agregar personas. Con esta funcionalidad, todo pedido a
las rutas de empresas y usuarios exige una sesión válida de Keycloak; sin ella se rechaza.

**Por qué esta prioridad**: sin esto el servicio no puede salir de la máquina del dueño. Es el requisito para
desplegar.

**Prueba independiente**: pedir cualquier ruta de empresas o usuarios sin sesión, con una sesión inventada y con una
sesión cerrada en Keycloak: las tres se rechazan; con una sesión válida, se atiende.

**Escenarios de aceptación**:

1. **[003-H1-E1]** **Dado** un pedido sin sesión, **cuando** pide la lista de empresas, **entonces** se rechaza como «no autenticado».
2. **[003-H1-E2]** **Dado** una sesión que Keycloak no reconoce o ya venció, **cuando** pide cualquier ruta, **entonces** se rechaza
   como «no autenticado».
3. **[003-H1-E3]** **Dado** una sesión que se cerró en Keycloak, **cuando** pasan unos segundos y pide de nuevo, **entonces** se
   rechaza.
4. **[003-H1-E4]** **Dado** cualquier pedido, **cuando** pide «salud» o «listo», **entonces** se atiende sin sesión.

---

### Historia 2 - El dueño de la plataforma maneja las empresas (Prioridad: P1)

Solo quien tiene el rol «admin-plataforma» en Keycloak puede crear empresas y ver la lista de todas.

**Por qué esta prioridad**: cada empresa es un cliente del CRM; crear una o ver a todas es una decisión del dueño de la
plataforma, no de una empresa.

**Prueba independiente**: con una sesión de admin-plataforma se crea una empresa y se ve la lista; con la sesión de una
persona sin ese rol, las dos cosas se rechazan.

**Escenarios de aceptación**:

1. **[003-H2-E1]** **Dado** admin-plataforma, **cuando** crea una empresa, **entonces** se crea.
2. **[003-H2-E2]** **Dado** una persona sin ese rol, **cuando** crea una empresa o pide la lista de todas, **entonces** se rechaza como
   «sin permiso».
3. **[003-H2-E3]** **Dado** una persona de la empresa A, **cuando** pide ver la empresa B, **entonces** recibe «no existe», como si B
   no existiera.

---

### Historia 3 - El Administrador maneja a las personas de su empresa (Prioridad: P1)

Dentro de una empresa, solo el rol Administrador puede agregar personas, cambiarles el rol y suspenderlas o
reactivarlas. Los demás roles de esa empresa solo pueden ver a las personas de su empresa.

**Por qué esta prioridad**: es la regla que el frontend ya muestra en la pantalla del Administrador.

**Prueba independiente**: con una sesión de Administrador de la empresa A se agrega a una persona; con una de
Marketing de A, agregar se rechaza pero ver la lista sí funciona; con una de la empresa B, todo sobre A se responde como
«no existe».

**Escenarios de aceptación**:

1. **[003-H3-E1]** **Dado** un Administrador activo de A, **cuando** agrega, cambia de rol o suspende a una persona de A, **entonces** se
   hace.
2. **[003-H3-E2]** **Dado** alguien de A con otro rol, **cuando** intenta lo mismo, **entonces** se rechaza como «sin permiso»; **y
   cuando** pide la lista de personas de A, **entonces** la ve.
3. **[003-H3-E3]** **Dado** alguien que no pertenece a A, **cuando** pide cualquier cosa de las personas de A, **entonces** recibe «no
   existe».
4. **[003-H3-E4]** **Dado** una persona con la membresía suspendida en A, **cuando** pide algo de A, **entonces** se trata como si no
   perteneciera a A.

---

### Historia 4 - La cuenta de Keycloak se enlaza con la persona del CRM (Prioridad: P2)

Una persona agregada por el Administrador con su correo entra con su cuenta de Keycloak, y el CRM la reconoce como esa
misma persona en todas sus empresas.

**Por qué esta prioridad**: sin el enlace no se sabe a qué empresas pertenece quien entra.

**Prueba independiente**: el Administrador agrega `rosa@…`; Rosa entra con su cuenta de Keycloak de ese correo y ve
su empresa; otra persona con otro correo no la ve.

**Escenarios de aceptación**:

1. **[003-H4-E1]** **Dado** una persona agregada con su correo, **cuando** entra por primera vez con una cuenta de Keycloak de ese
   correo, **entonces** queda enlazada y las siguientes veces se la reconoce por su cuenta, aunque cambie de correo.
2. **[003-H4-E2]** **Dado** una cuenta de Keycloak cuyo correo no está verificado, **cuando** entra por primera vez, **entonces** no se
   enlaza y se rechaza: así nadie entra con el correo de otra persona.

---

### Casos límite

- Keycloak no responde: el pedido se responde «no disponible» (503), nunca se deja pasar sin validar.
- Una misma persona con sesión en dos empresas: cada pedido se juzga con su rol en la empresa de la ruta.
- La empresa está suspendida: a sus personas se les niega todo; solo admin-plataforma la ve y la reactiva.
- La primera persona de una empresa nueva: la agrega admin-plataforma, que puede manejar a las personas de cualquier
  empresa.

## Requisitos *(obligatorio)*

### Requisitos funcionales

- **FR-001**: Toda ruta de empresas y de usuarios DEBE exigir una sesión válida de Keycloak; «salud» y «listo», no.
- **FR-002**: Cada sesión DEBE validarse con Keycloak; una sesión cerrada o revocada DEBE dejar de servir en pocos
  segundos (lo que dura lo guardado en memoria).
- **FR-003**: Sin sesión o con sesión inválida, la respuesta DEBE ser «no autenticado» (401); sin permiso, «sin permiso»
  (403); una empresa a la que no pertenece, «no existe» (404).
- **FR-004**: Solo el rol de Keycloak «admin-plataforma» DEBE poder crear empresas y ver la lista de todas.
- **FR-005**: Dentro de una empresa, solo el rol Administrador (con su membresía activa) DEBE poder agregar personas,
  cambiarles el rol y suspenderlas o reactivarlas.
- **FR-006**: Cualquier persona con membresía activa en una empresa DEBE poder ver la empresa, sus roles y sus personas.
- **FR-007**: La cuenta de Keycloak DEBE quedar enlazada a la persona del CRM la primera vez que entra, por su correo, y
  después reconocerse por la cuenta.
- **FR-008**: Si Keycloak no responde, el pedido DEBE rechazarse como «no disponible», nunca dejarse pasar.
- **FR-009**: Cada negación de permiso DEBE quedar en las trazas con el id del pedido, sin el token.
- **FR-010**: El enlace por correo DEBE exigir que Keycloak dé el correo como verificado.
- **FR-011**: admin-plataforma DEBE poder ver y manejar a las personas de cualquier empresa (así agrega al primer
  Administrador).
- **FR-012**: Si la empresa está suspendida, sus personas NO DEBEN poder ver ni cambiar nada de ella; admin-plataforma
  sí.
- **FR-013**: Editar los datos de una empresa, suspenderla y reactivarla DEBE quedar solo para admin-plataforma (por
  defecto, cambiable por el dueño).

### Entidades

- **Identidad**: la cuenta de Keycloak de una persona (quién la emite y su id ahí). Una persona puede tener una.
- **Persona**: la del CRM, ya existente; se enlaza con su identidad.
- **Rol de plataforma**: «admin-plataforma», vive en Keycloak, no en una empresa.
- **Rol de empresa**: los 5 roles ya existentes; el Administrador maneja a las personas.

## Criterios de éxito *(obligatorio)*

### Resultados medibles

- **SC-001**: El 100 % de los pedidos sin sesión válida a rutas de empresas o usuarios se rechaza (comprobado por
  pruebas para cada ruta).
- **SC-002**: Una sesión cerrada en Keycloak deja de servir en menos de 30 segundos.
- **SC-003**: Ninguna persona puede ver ni cambiar nada de una empresa a la que no pertenece (pruebas de cada ruta con
  una persona de otra empresa).
- **SC-004**: Con Keycloak caído, ningún pedido se atiende como si tuviera sesión.

## Supuestos

- El inicio de sesión (pantalla, contraseña, recuperación) lo hace Keycloak; el backend solo recibe y valida la sesión.
- En local, Keycloak corre con el `deploy/local/compose.yaml` y un realm de desarrollo con cuentas de prueba.
- La sesión llega en la cabecera `Authorization` del pedido, como pide OAuth 2.
