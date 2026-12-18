# Meta simulado para campañas de la misma API

Ricardo aprobó el 18 de diciembre de 2026 el artefacto Plan-Rust-B3.html sobre el ensayo conjunto 312f090, antes de integrar la fase 5. Quiere comprobar en local qué ocurre con un formulario de anuncios y con los registros recibidos desde la landing sin repetir una persona, una lectura ni un envío.

## Historias y aceptación

1. **[032-R1]** El equipo recibe únicamente avisos con firma correcta, responde al reto válido y conserva una vez cada aviso repetido. El procesamiento posterior respeta la empresa del canal, su estado y la declaración de consentimiento de la campaña. Se pueden consultar los motivos de error sin leer contenido personal ni avisos ajenos. Aplican 024-R31 y R32 y A34 a A37, A39 y A79 a A83.
2. **[032-R2]** El equipo puede comprobar por hora la actividad de su Pixel. Las lecturas manual y periódica evitan solapamientos, actualizan horas corregidas y liberan la reserva al fallar. Aplican 024-R29, A32 y A71 a A75.
3. **[032-R3]** Una inscripción completa y calificada entrega al simulador los dos eventos de la cola con sus identificadores originales. El mismo registro no duplica el envío. Se protegen los datos de contacto y se retiran del contenido al cerrar el trabajo. Las pruebas y los parciales no generan conversiones. Aplican 024-R33 y A38.
4. **[032-R4]** El modo de ensayo es explícito, está apagado por defecto y no puede dirigir solicitudes fuera de la máquina. Sin secretos en trazas, sin cambios de diseño y sin usar proveedores reales. Aplican 024-R34 y R35.

## Criterios de éxito

Los cuatro escenarios se comprueban con pruebas locales de casos de uso, integración, rechazo, el servicio y PostgreSQL 18 de prueba con Keycloak. Maestro recorre el acceso existente a Campañas y se verifican los efectos mediante la misma API. La entrega exige revisión independiente, verificación completa, E2E y revisión de registros por el arnés. Se eliminan los servicios temporales del ensayo. No se publica ni se fusiona.

## Alcance

Rigen la [024](../024-campanas-landings-leads/spec.md) y su plan §10 y §16. No incluye cambios en las pantallas, conexiones reales ni los bloques B4 y B5.

## Aclaraciones

- El trabajo local aprobado cubre las cuatro operaciones de B3 sobre la rama de ensayo. El acceso a los orígenes de red se limita al simulador. Las demás tareas y las decisiones de producción permanecen separadas.
- A37 y A79 se prueban por separado. Para un formulario sin campaña identificable, el contrato de Seguimiento exige consentimiento. Se consultó al dueño el origen de esa evidencia. Se aísla esta variante y se avanza con el rechazo sin declaración de campaña conocida, la verificación del origen, la cola y las lecturas, cuyo comportamiento ya está definido.
