# Generar la página de registro desde una campaña

La persona de Coordinación quiere elegir los ponentes, generar una landing a partir de los datos de su campaña y comprobarla antes de aprobarla. Este recorrido aplica el [bloque B2 de la spec 024](../024-campanas-landings-leads/spec.md), que conserva el aspecto del proyecto original. Se ensaya en local.

## Escenarios de uso y pruebas

### 1. Elegir datos y pedir la página

1. **[031-R1]** Coordinación y Administración de la empresa pueden pedir la generación de una campaña visible y consultar su avance. Repetir el pedido con la misma clave devuelve el mismo trabajo. Una persona sin permiso no puede generarla ni usar una campaña ajena.
2. **[031-R2]** El pedido exige al menos un ponente de la marca con permiso vigente. Se conserva el orden, se comprueban los permisos de nuevo al armar la página y se rechazan una sesión pasada y un cuestionario ausente. Una sección sin datos autorizados se omite con un aviso.

### 2. Revisar y conservar la versión aprobada

3. **[031-R3]** El diseñador de ensayo produce una página con el titular de la campaña, los datos del evento y el formulario. La generación deja un informe y un paquete descargable para las personas con acceso. Una página que no pasa un control bloqueante queda sin entregar.
4. **[031-R4]** Volver a generar una página no reemplaza la que ven los visitantes hasta que se apruebe la nueva. La persona visitante no puede abrir las fuentes del diseño ni los archivos de otra empresa.

### 3. Completar el registro de prueba

5. **[031-R5]** La casilla inicial con el consentimiento de la campaña es obligatoria. Completar los pasos con los mismos datos e identificador registra a una sola persona. Reenviar el último paso no duplica el registro.

### Casos límite

Se comprueban los pedidos repetidos y la pérdida de permiso del ponente. Si el diseñador intenta reemplazar el contenido fijo, el pedido se detiene. La falta de cupo no debe originar un cobro alternativo.

## Requisitos

La campaña, sus fechas y precios, las preguntas, los datos de marca y el consentimiento son responsabilidad del CRM. El diseñador solo participa en la presentación. La autorización de generación es distinta de la autorización de publicación. Rigen los límites de la spec 024, R12 a R19, R21, R24 y R37 a R40.

### Entidades

La campaña tiene una página en edición y una aprobada. El pedido vincula la campaña, la persona solicitante y los ponentes elegidos. La página reúne los datos comprobados, el formulario y su revisión.

## Criterios de éxito

Se ejecutan los cinco escenarios contra la misma empresa de ensayo, con cuentas autorizadas y sin autorización, sin contactos reales ni publicación externa. Se comprueba desde navegador el registro con y sin consentimiento. El cierre visual requiere contrastar móvil y escritorio con el original y la aprobación de Ricardo cuando cambie lo visible.

## Supuestos y alcance

Este recorrido depende del registro de B1. La lectura de Meta, las referencias y fotos avanzadas y la importación de Systeme.io pertenecen a B3, B4 y B5. Se conserva la decisión de probar la suscripción real únicamente con autorización aparte.

## Aclaraciones del 18 de diciembre de 2026

- El pedido conserva el permiso de generación reservado a Coordinación y Administración. La consulta requiere permiso para ver la campaña. La selección se restringe a la marca de esa campaña.
- Se conserva una versión en edición y una aprobada (decisión X1). Se conserva el consentimiento en el primer paso (decisión 30) y la lista ordenada de ponentes (A67 a A69).
- La aprobación para ensayar este bloque antes de integrar la fase 5 y la aceptación de diferencias visuales corresponden al dueño. No se avanza al código sin la primera.

Ricardo autorizó el 18 de diciembre de 2026 «b2 con maestro en local» según el plan presentado. Pidió además mejorar la presentación de la página e incluir imágenes y movimiento. La composición y las interacciones las controla el kit. No se ejecutan instrucciones ni programas escritos por el modelo. La revisión visual final queda a cargo de Ricardo.
