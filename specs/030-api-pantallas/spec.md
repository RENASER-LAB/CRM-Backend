# Una empresa y una API para las 23 pantallas del CRM

Ricardo quiere que sus equipos trabajen sobre la misma empresa en el navegador sin cambiar de servidor al pasar de eventos y campañas a creación, aprobación y resultados.

## Recorridos y aceptación

1. **[030-R1]** Gerencia y Atención consultan un evento y sus pagos en el mismo servicio donde Coordinación puede consultar la campaña y aprobar una publicación. Deben funcionar los tres grupos de rutas después de arrancar el servicio una sola vez.
2. **[030-R2]** Tras actualizar cualquiera de los dos esquemas de prueba, se conservan las migraciones de cada módulo. Un segundo arranque admite las mismas tablas y permisos. Sin sesión se rechaza el pedido y cambiar de empresa no entrega datos ajenos.

## Criterios de éxito

1. Verificación rápida, completa y E2E de Rust con salida cero. Actualización de 020/024 B1 y 023 comprobada en bases locales distintas.
2. Frontend compilado con una sola URL. Pruebas de navegador y Maestro con cuentas de ensayo y evidencia de las 23 rutas. Probar la demo por separado, sin credenciales.

## Aclaraciones del 18 de diciembre de 2026

Ricardo aprobó el plan «Un solo servidor para las 23 pantallas» para integrar 020, 023 y 024 B1 sin fusionar ramas ni usar servicios reales. Rigen los permisos actuales y los límites de cada contrato. El envío a redes usa únicamente el simulador. Fuera de alcance quedan reescritura de piezas devueltas, nuevas autorizaciones, proveedores y criterios de atribución.
