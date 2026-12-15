# Especificación: notificaciones por correo

**Rama**: `feature/notificaciones` (sale de `feature/cqrs-ligero`)

**Creada**: 2026-12-15

**Estado**: Implementada; decisiones por confirmar al final

**Qué es**: el CRM manda correos por una cola guardada en PostgreSQL y un trabajador asíncrono, sin que ningún pedido
HTTP espere al servidor de correo. El primer caso real es el aviso a una persona cuando un Administrador la agrega a una
empresa.

## Decisiones del dueño (2026-12-15)

- **Crate aprobado**: `lettre` 0.11.26, con Tokio y TLS por `rustls` desde el inicio, con solo las `features`
  necesarias (anotado en `.claude/rules/stack-tecnologico.md`).
- **Local**: Mailpit (`axllent/mailpit:v1.35.1`) **sin TLS**. **Producción**: TLS implícito o STARTTLS **obligatorio**, con
  validación de certificados y **sin retroceso** a texto plano. Configuración distinta por entorno; la clave nunca se
  imprime. En modo local solo vale un host de loopback: así nadie manda correo real sin TLS por error.
- **Cola persistente en PostgreSQL y trabajador asíncrono**: tabla de salida en el esquema propio del módulo, trabajador
  de Tokio supervisado, cancelable y acotado (ARCH-07), lotes con `FOR UPDATE SKIP LOCKED`, reintentos con espera
  creciente y tope, idempotente, apagado ordenado con la señal de `apps/api`, y nunca esperar al SMTP con una
  transacción abierta (ARCH-06).
- **Hexagonal**: `lettre` es el adaptador de **salida**; el dominio y la aplicación no lo conocen; el puerto es
  `EnviarCorreo`.
- **La recuperación de contraseñas la hace Keycloak**: no se duplica en Rust.
- **Mínimo privilegio** en la base y **seguridad por fila** si la tabla tiene `empresa_id`.
- **CloudFront** gestiona el HTTPS web aparte: no se toca.

## Cómo funciona

```
POST …/usuarios ──► usuarios (agrega) ──► decorador de apps/api ──► EncolarAviso (API de notificaciones)
                                                                        │ INSERT idempotente (transacción corta)
                                                                        ▼
                                                   notificaciones.envios  (pendiente)
                                                                        │ 1. tomar lote (UPDATE … SKIP LOCKED, arriendo)
              Trabajador de Tokio (supervisado) ────────────────────────┤ 2. enviar por SMTP (sin transacción abierta)
                                                                        │ 3. registrar resultado (transacción corta)
                                                                        ▼
                                                      enviado | pendiente (reintento) | fallido
```

- **Tomar** es un solo `UPDATE … RETURNING` sobre las filas que da `SELECT … FOR UPDATE SKIP LOCKED`: sube `intentos` y
  corre `proximo_intento` hacia adelante (el *arriendo*). Mientras el arriendo no venza, ningún otro trabajador toca la
  fila; si el servicio se cae a mitad de un envío, la fila vuelve a estar disponible al vencer el arriendo.
- **El arriendo cubre el lote entero.** Los envíos de un lote se mandan uno tras otro, pero todos quedan arrendados desde
  que se toman; el último puede salir, en el peor caso, `lote × tiempo máximo por envío` después. Por eso el arriendo tiene
  que ser mayor o igual que `lote × tiempo máximo por envío + 30 s de margen`. `ConfigCola::nueva` lo exige (la
  configuración no existe si no se cumple) y `apps/api` lo valida al arrancar con el tiempo real del adaptador de correo.
  Alternativas que descarté por más complejas: arrendar fila por fila (un viaje más a la base por envío) o renovar el
  arriendo mientras se manda (otra escritura y otra condición de carrera).
- **Registrar** exige `estado = 'pendiente'` y el mismo número de `intentos` con que se tomó: un resultado tardío de un
  trabajador cuyo arriendo venció no pisa al que tomó la fila después.
- La garantía honesta es de **«al menos una vez»**: SMTP no tiene confirmación transaccional. Si el servicio se cae entre
  que el servidor aceptó el correo y que se registró, el correo se reenvía; lleva el mismo `Message-ID` para que quien lo
  recibe pueda reconocerlo. Fuera de esa ventana no hay duplicados.

## Requisitos

1. **[010-R1]** El módulo `notificaciones` tiene su esquema de PostgreSQL, su migración y su registro de migraciones
   (ARCH-04). La tabla `notificaciones.envios` guarda, por envío: empresa, clave de idempotencia, destinatario (correo y
   nombre), asunto, cuerpo, estado (`pendiente`, `enviado` o `fallido`), intentos, próximo intento y último error.
2. **[010-R2]** Encolar es idempotente: el mismo hecho (misma clave) encolado dos veces, incluso a la vez, deja **un solo**
   envío. La base lo garantiza con una restricción única.
3. **[010-R3]** El trabajador es una tarea de Tokio supervisada (si entra en pánico se registra y se relanza con espera),
   cancelable por la señal de apagado y acotada: lotes de tamaño fijo, un envío a la vez y un tiempo máximo por envío.
4. **[010-R4]** Nunca se espera al servidor SMTP con una transacción abierta ni con una conexión del pool reservada: tomar,
   enviar y registrar son tres pasos, cada uno en su propia transacción corta (ARCH-06).
5. **[010-R5]** Un fallo transitorio (conexión, tiempo agotado, respuesta 4xx, TLS) reintenta con espera que crece al doble
   en cada intento y tiene un tope; un fallo permanente (respuesta 5xx de rechazo, dirección inválida) pasa a `fallido`
   sin reintentos. Al agotar el tope de intentos pasa a `fallido`. Un envío tomado tantas veces que ya no tiene intentos
   (el servicio se cayó cada vez) también pasa a `fallido` al volver a tomarse, y no se envía.
6. **[010-R6]** Dos trabajadores a la vez nunca toman el mismo envío (`SKIP LOCKED`), y un resultado tardío no pisa a
   otro (el número de intento es el candado). El correo lleva un `Message-ID` fijo por envío.
7. **[010-R7]** Al recibir la señal de apagado, el trabajador termina el envío en curso, no toma más y `apps/api` espera
   su fin, a la vez que a los pedidos en curso y a la tarea de roles base (spec 007), con un solo tope de 45 s contado desde la
   señal (un envío tarda hasta 30 s y una vuelta de roles tiene su propio tope de 30 s).
   El aviso de apagado llega a las tareas siempre, también si el servidor termina por un error.
8. **[010-R8]** `lettre` solo lo usa `notificaciones-outbound`. El dominio y la aplicación no lo conocen: la aplicación
   pide `EnviarCorreo` (puerto de salida). Una prueba de arquitectura lo hace cumplir y tiene su caso negativo.
9. **[010-R9]** La configuración de correo sale de variables de entorno: `CRM_SMTP_MODO` (`local`, `tls-implicito` o
   `starttls`; sin ella el servicio no arranca), `CRM_SMTP_HOST`, `CRM_SMTP_PUERTO` (por defecto 1025, 465 o 587 según el
   modo), `CRM_SMTP_USUARIO`, `CRM_SMTP_CLAVE` y `CRM_SMTP_REMITENTE`. La clave nunca se imprime: ni en trazas ni en
   `Debug`.
10. **[010-R10]** En modo `local` solo se acepta un host de loopback (`localhost` o una IP de loopback) y no se aceptan
    credenciales (irían en texto plano). Con otro host, el servicio no arranca.
11. **[010-R11]** En `tls-implicito` y `starttls` los certificados se validan contra los certificados raíz del sistema y
    nunca se vuelve a texto plano: si el servidor no ofrece TLS no se manda ni la clave ni el correo, y el envío queda
    como fallo transitorio. Estos modos exigen usuario y clave.
12. **[010-R12]** Mínimo privilegio: `crm_app` solo tiene `SELECT`, `INSERT` y `UPDATE` sobre `envios` (sin `DELETE` ni
    `TRUNCATE`). La tabla tiene seguridad por fila por `empresa_id`: encolar solo pasa dentro de la transacción de una
    empresa y los pedidos de una empresa no ven los envíos de otra. El trabajador ve todas las empresas solo con su propia
    política (`SELECT` y `UPDATE`), nunca `INSERT`.
13. **[010-R13]** Caso real: cuando un Administrador (o admin-plataforma) agrega a una persona a una empresa, se encola un
    correo de aviso a esa persona, **una sola vez por empresa y persona**. Lo orquesta `apps/api` con un decorador de los
    comandos de usuarios, sin que usuarios conozca a notificaciones. Si encolar falla, la persona igual queda agregada, se
    deja una traza con los ids y se responde igual que hoy.
14. **[010-R14]** El correo es solo texto plano. Los datos que vienen de personas (nombres) se limpian de caracteres de
    control antes de ir al asunto o al cuerpo. El último error guardado y las trazas nunca llevan el correo del
    destinatario, la clave ni el texto del servidor SMTP: solo un motivo corto y el código numérico.
15. **[010-R15]** Para desarrollar en local, `deploy/local/compose.yaml` levanta Mailpit solo en `127.0.0.1`. El E2E
    levanta un Mailpit desechable y comprueba por su API HTTP que llegó el correo del caso real.

16. **[010-R16]** El arriendo cubre el lote entero: `arriendo ≥ lote × tiempo máximo por envío + margen` (30 s). Se valida al
    configurar la cola; con una relación rota el servicio no arranca. Una prueba falla si alguien sube el lote o baja el
    arriendo sin cumplirla. El apagado espera, con un solo tope contado desde la señal, a los pedidos en curso y al envío
    en curso a la vez.

## Terminado

1. `pesado.sh scripts/verificar.sh` sale en 0, con las pruebas de [010-R1] a [010-R14]: dominio, casos de uso con
   dobles, integración contra PostgreSQL 18 (reintento, tope, no duplicar, `SKIP LOCKED` con dos trabajadores, seguridad
   por fila y privilegios), el adaptador contra un servidor SMTP de prueba hecho en la propia prueba, el modo local que
   rechaza hosts que no son de loopback y los modos TLS que no aceptan texto plano.
2. `pesado.sh scripts/e2e.sh` sale en 0, con el correo del caso real recibido en Mailpit ([010-R15]).
3. Un commit por pieza terminada, sin `push` ni PR hasta que el dueño lo pida.

## Fuera de alcance

- Recuperación de contraseñas, verificación del correo y cualquier flujo de identidad: son de Keycloak.
- Plantillas HTML, adjuntos, bandejas de entrada, reenvío manual de los `fallido` y pantallas para ver la cola.
- Otros avisos además del de «persona agregada a una empresa».
- HTTPS de la web (CloudFront).

## Documentación consultada (versiones fijadas)

- `lettre` 0.11.26: <https://docs.rs/lettre/0.11.26/lettre/> (`AsyncSmtpTransport::relay`, `starttls_relay`,
  `builder_dangerous`, `Tls::Required`, `transport::smtp::Error`) y las `features` de su `Cargo.toml`:
  `smtp-transport`, `builder`, `tokio1`, `tokio1-rustls`, `aws-lc-rs` y `rustls-native-certs`.
- PostgreSQL 18: bloqueos por fila y `SKIP LOCKED` <https://www.postgresql.org/docs/18/sql-select.html#SQL-FOR-UPDATE-SHARE>;
  seguridad por fila <https://www.postgresql.org/docs/18/ddl-rowsecurity.html>; privilegios
  <https://www.postgresql.org/docs/18/ddl-priv.html>.
- SQLx 0.9.1: <https://docs.rs/sqlx/0.9.1/sqlx/>. Tokio 1.54.2: <https://docs.rs/tokio/1.54.2/tokio/>.
- SMTP: RFC 5321 (<https://www.rfc-editor.org/rfc/rfc5321>), STARTTLS en RFC 3207 y TLS implícito en RFC 8314.
- Mailpit v1.35.1: <https://mailpit.axllent.org/docs/> (SMTP en 1025 y API HTTP en `/api/v1/messages`).

## Valores que fijé

| Qué | Valor | Dónde |
|---|---|---|
| Envíos por vuelta | 5 | `apps/api/src/lib.rs` |
| Arriendo de un lote tomado | 300 s (5 × 30 s + 30 s de margen = 180 s como mínimo) | `apps/api/src/lib.rs` |
| Tope de apagado, contado desde la señal, para pedidos, envío en curso y vuelta de roles a la vez | 45 s (un envío o una vuelta de roles tardan hasta 30 s) | `apps/api/src/lib.rs` |
| Intentos por envío y espera entre ellos | 8; 30 s, 1 min, 2 min… hasta 1 h | `apps/api/src/lib.rs` |
| Descanso del trabajador sin trabajo | 3 s; con errores de la cola 5 s, 10 s… hasta 60 s | `notificaciones-inbound` |
| Tiempo máximo de un envío completo por SMTP | 30 s | `ConfigSmtp` |
| Puerto por defecto | `local` 1025, `tls-implicito` 465, `starttls` 587 | `ConfigSmtp` |

## Viajes a la base

Tras el rebase sobre `feature/cqrs-ligero` (HEAD `e1d8c65`) las demás rutas quedan como en CQRS (`POST /v1/empresas` 7). Solo cambia una ruta de la prueba `apps/api/tests/sentencias.rs`: `POST /v1/empresas/{id}/usuarios` pasa de 8 a 13
(1 para leer el nombre de la empresa y 4 para encolar: `BEGIN`, `set_config`, `INSERT` y `COMMIT`). El trabajador manda
el correo después y no cuenta en ninguna ruta.

## Decisiones por confirmar

El agente las tomó para poder avanzar; el dueño las confirma o las cambia.

1. **El aviso se encola en su propia transacción, no en la de agregar a la persona.** El dueño pidió encolar «en la misma
   transacción que el hecho cuando aplique»; aquí no aplica sin romper ARCH-04 (cada módulo tiene su esquema y su
   transacción, y usuarios no puede escribir en las tablas de notificaciones). Consecuencia: si la base se cae justo entre
   las dos, la persona queda agregada y sin aviso; se deja una traza `ERROR` con los ids y no se reintenta. Alternativas:
   (a) una función SQL pública de notificaciones que usuarios llame dentro de su transacción (rompe el aislamiento entre
   módulos); (b) una tabla de eventos de usuarios leída por notificaciones (el dueño descartó los eventos por ahora);
   (c) un trabajo que reconcilie membresías sin aviso.
2. **`POST …/usuarios` sube de 8 a 13 viajes a la base** (ver arriba). Se podría bajar a 9 con un `INSERT` de una sola
   sentencia sin transacción explícita, pero se aparta del patrón de `transaccion_de`.
3. **Un solo rol de base (`crm_app`) para los pedidos y para el trabajador.** La política `app.trabajador` evita que un
   pedido de una empresa lea la cola de otra por descuido, pero no frena a código malicioso que se ponga ese ajuste. Si se
   quiere frenarlo, hace falta un rol `crm_notificador` con su propia URL (y su propio pool).
4. **Garantía «al menos una vez».** Ver «Cómo funciona». Un envío no se manda dos veces salvo que el servicio se caiga
   entre que el servidor aceptó el correo y que se registró.
5. **Un fallo de autenticación del servicio ante el servidor de correo (530, 534, 535 y 538) se trata como pasajero**, no
   como rechazo del correo: es un problema de configuración y los correos no deben darse por perdidos por eso. Aun así,
   al octavo intento (unas 2 horas) pasan a `fallido`.
6. **Los `fallido` se quedan en la tabla sin reenvío manual** (fuera de alcance). Sirven de registro.
7. **El texto del correo lo redacté yo** (`plantillas.rs`): asunto «Te agregaron a {empresa} en el CRM de Renaser» y un
   cuerpo corto que dice la empresa y el rol. No dice cómo entrar al CRM porque no hay una dirección decidida.
8. **`rustls-native-certs` y `aws-lc-rs`.** Para validar certificados usé las CA del sistema (el servidor de producción
   necesita el paquete `ca-certificates`) en vez de `rustls-platform-verifier`: así no entra `webpki-root-certs` (licencia
   `CDLA-Permissive-2.0`) ni los crates de Android. Como motor criptográfico, `aws-lc-rs` (lo recomienda `lettre`; `ring`
   está en desuso). Compila sin `cmake`.
9. **(Resuelta por el dueño el 2026-12-15.)** **Se agregan `ISC` y `0BSD` a las licencias permitidas** de `cargo deny`: las dos
   son permisivas y aprobadas por la OSI, e `ISC` es la licencia de `rustls-webpki` y de `aws-lc`. Las traen `aws-lc-rs`,
   `aws-lc-sys`, `rustls-webpki` y `untrusted` (`ISC`) y `quoted_printable` (`0BSD`). Esta rama no tiene `deny.toml` (llega
   con el PR #2): al rebasar sobre `main` se agregan a su lista con este comentario; aquí no se crea el archivo.
10. **`CRM_SMTP_MODO`, `CRM_SMTP_HOST` y `CRM_SMTP_REMITENTE` son obligatorias, también en desarrollo.** Sin ellas el servicio no
    arranca. Así no se puede mandar correo por olvidar configurarlo; el costo es que quien arranca a mano tiene que
    ponerlas (los valores para Mailpit están en `deploy/local/compose.yaml`).
11. **El camino feliz con TLS no está probado de punta a punta.** Sin un servidor TLS de prueba (haría falta un crate para
    generar certificados), las pruebas demuestran que los dos modos TLS empiezan el saludo de TLS, que no mandan la clave ni el
    correo a un servidor de texto plano y que el modo `starttls` falla si el servidor no ofrece STARTTLS. Lo que no se prueba
    es un envío exitoso por TLS con certificado válido: conviene hacerlo una vez contra el servidor de correo real de
    pruebas antes de producción.
12. **`lettre` 0.11.26 no pone tiempo máximo a lo que responde el servidor** (solo a la conexión TCP): lo puse yo con
    `tokio::time::timeout` alrededor de todo el envío.
13. **`ConsultaEmpresas` (API de empresas) gana el método `nombre`**, para nombrar la empresa en el aviso. Es un cambio
    aditivo en otro módulo.
14. **`Correo` está duplicado** en `usuarios-domain` y `notificaciones-domain` (misma regla): el dominio de un módulo no
    depende del de otro. Si se quiere una sola, iría en `kernel`.
15. **`tokio` con `io-util` solo en las pruebas** de `notificaciones-outbound` (para el servidor SMTP de mentira).

## Notas tras la 2.ª revisión
- El margen del arriendo (30 s) es para todo el lote. Si la base estuviera muy degradada (cinco registros más la espera
  de una conexión del pool), el último resultado podría llegar después del arriendo; entonces otro trabajador reintenta
  y el correo podría salir dos veces. Es poco probable; si pasa, subir `MARGEN_DEL_ARRIENDO`.
- Entrega «al menos una vez»: un envío cortado por el tope o por un apagado se reenvía al vencer su arriendo. El
  `Message-ID` fijo por envío ayuda a que el cliente de correo no lo muestre dos veces.

## Pendientes del dueño

Lo que el revisor señaló y no se implementó aquí. Decide el dueño.

1. **Tope de correos por empresa y por hora.** Un Administrador puede hacer que el CRM mande un correo a cualquier dirección
   que agregue como persona. Hace falta un límite (y quizás una verificación de la dirección) antes de abrir el CRM a clientes.
2. **Retención.** Las filas `enviado` y `fallido` guardan el correo del destinatario y el texto para siempre. Propuesta: una
   purga periódica (por ejemplo, borrar el texto y el correo a los 30 días de `enviado` y a los 90 de `fallido`, y las filas a
   los 180), con su propia migración y un permiso de borrado solo para esa tarea.
3. **Dónde vive la regla «`lettre` solo en `notificaciones-outbound`».** Hoy está en `architecture-tests` y en
   `.claude/rules/stack-tecnologico.md`, no en `arquitectura.md`, que escribe el dueño. Si la quiere como regla de
   arquitectura, que la escriba él.
4. **El camino feliz con TLS real** (certificado válido, `tls-implicito` y `starttls`) se prueba una vez contra un servidor
   de correo real de pruebas antes de producción (ver la decisión 11).
