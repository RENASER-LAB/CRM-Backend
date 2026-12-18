# Entrega del generador de la 024 B2

## Antes de implementar

- [x] T001 Generador. Comprobar decisiones de la 024 y anotar recorridos en `spec.md`, criterios, contratos y fuentes en `plan.md`.
- [x] T002 Principal. Registrar en `spec.md` la autorización del dueño para el ensayo local hasta que la fase 5 esté en la rama principal.

## 1. Elegir datos y pedir la página

- [x] T003 [US1] Generador. Ampliar las migraciones y las operaciones de `modules/ia` y `modules/archivos`. Probar exclusividad de referencias, conservación de la cola de publicaciones y rechazo de datos ajenos.
- [x] T004 [US1] Generador. Validar ponentes vigentes, sesiones y campaña mediante los contratos de `modules/anuncios`, `modules/eventos` y `modules/campanas`. Comprobar fecha pasada, ausencia de ponentes y revocación.
- [x] T005 [US1] Generador. En `modules/generador`, pedir y consultar un trabajo de la empresa. Comprobar denegación, repetición y trazas de la operación para R1 y R2.

## 2. Generar y conservar la versión que ve el público

- [x] T006 [P] [US2] Kit. En `modules/generador/outbound/src/kit.rs` y `kit/`, construir con datos de prueba el formulario y las vistas del evento. Probar la casilla inicial, las rutas y la protección del contenido fijo. El responsable del kit solo modifica esos archivos.
- [x] T007 [US2] Generador. En `modules/generador`, controlar la respuesta del diseñador, revisar la página y limitar el paquete. Probar resultado válido y rechazos. Aplicar los límites de la 024.
- [x] T008 [US2] Generador. Desde `apps/api` conectar operaciones y trabajador, desde `modules/campanas` servir la versión aprobada. Probar permisos de descarga, lectura pública sin acceso a fuentes y conservación de la página aprobada para R3 y R4.
- [x] T009 [US2] Generador. En `docs/api/openapi.json` y `apps/api/tests`, comprobar las rutas con sesión y los cambios de estado, con la medición de consultas y pruebas de aislamiento.

## 3. Probar el registro

- [x] T010 [US3] Generador. Usar el modelo de ensayo y el receptor de la 024 en `scripts/e2e.sh`. Comprobar el pedido, el paquete, el registro y la repetición sin duplicados para R5.
- [x] T011 [US3] Principal. Ensayar el formulario con Maestro y revisar móvil y escritorio frente al proyecto original. Conservar capturas y la decisión visual del dueño en la evidencia del arnés.

## Revisión y entrega

- [x] T012 Revisor independiente. Auditar el diff, los contratos y los límites. Registrar hallazgos y evidencias.
- [x] T013 Verificador independiente. Ejecutar verificación y E2E del arnés con código de salida y comprobación del registro.
- [x] T014 Principal. Documentar entregas, límites y dependencias en `PROGRESO.md` y en el pedido local.

T002 precede al código. T006 es independiente de T003 a T005 una vez definido el contrato. T007 y T008 requieren el kit. El generador tiene un solo responsable de migraciones en todos sus módulos. Se prueba en local y se coordina un turno para cada compilación pesada.

La [evidencia del implementador](evidencia.md) incluye mediciones y controles de la pieza. La comprobación del servicio completo y el resultado de Maestro los registra el equipo que lleva esos turnos.

Los resultados de T010 a T014 y los límites del ensayo constan en el [pedido de cambios](pedido-de-cambios.md).
