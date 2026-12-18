# Plan para generar la página de una campaña

## Resumen

Trabajo local sobre la rama integrada `e91d5ce`. La [024](../024-campanas-landings-leads/plan.md) define el bloque B2 y los límites de cada tarea. El ensayo no publica una campaña ni usa servicios reales. El cierre de la 024 completa corresponde a Ricardo tras los demás bloques y las comprobaciones visuales.

## Contexto técnico

- R1 y R2. El generador solicita la campaña por el contrato de campañas y los recursos y las fechas por los módulos que los poseen. Se comprueban permiso, empresa, marca, orden y vigencia al recibir el pedido y al ejecutarlo. Se aprovechan los permisos de la 024.
- R3. El trabajador supervisado toma los pedidos de campaña de la cola de IA. La cola de publicaciones solo toma los suyos. El diseñador devuelve datos al kit y se comprueban rutas, límites, formulario e informe antes de almacenar el paquete. En esta prueba se usa el modelo falso de la 012.
- R4. Solo campañas puede cambiar el archivo en edición. La aprobación previa se conserva. El servidor de archivos restringe la lectura pública al contenido web aprobado y oculta las fuentes. La descarga con sesión usa el permiso de lectura de campaña.
- R5. La casilla de consentimiento precede al primer envío. El código de registro se conserva para el resto de pasos. Se prueba con el receptor de B1 y con Maestro.

## Constitución e impacto

Se conservan los esquemas, las transacciones por empresa y el usuario `crm_app`. Se usa el diseño hexagonal del generador aprobado en el plan 024 §3, con operaciones por las API públicas de los módulos. Las llamadas a modelos y el armado de archivos se realizan fuera de una transacción. La reserva del trabajo vence al detenerse el proceso. La entrega se condiciona a que el trabajo siga vigente. Las capturas de prueba y las credenciales quedan fuera de git.

Solo se emplean dependencias autorizadas en el plan 024 §17 en los adaptadores de salida. Ningún cambio de versión de los componentes del proyecto ni modificación de su arquitectura. Se avisó al agente principal del impacto en Cargo, `apps/api`, la documentación del contrato y los módulos compartidos. Los guiones de verificación, la revisión independiente y la prueba de rechazo se describen en [quickstart.md](quickstart.md).

## Estructura del proyecto

- [Contratos de navegador](contracts/http.md) y [datos](data-model.md).
- [Fuentes oficiales](research.md). La interfaz del kit y las pruebas de representación pertenecen a su responsable.
- Casos de uso, dominio y adaptadores de `modules/generador`. Los módulos existentes reciben las operaciones y migraciones de sus propios datos. `apps/api` conecta los servicios. El contrato se mantiene en `docs/api/openapi.json`.

## Seguimiento de complejidad

La campaña se vincula con el trabajo por empresa. Los identificadores reservados de publicaciones en la 012 conservan su comportamiento. El [issue 54](https://github.com/RENASER-LAB/CRM-Backend/issues/54) exige cambiar la entrega de publicaciones y queda separado. La ampliación del navegador de la 024 requiere su propia especificación antes de acreditar la revisión completa. Para el ensayo se comprueba el navegador real por separado y se identifican las mediciones que no se hayan cubierto.
