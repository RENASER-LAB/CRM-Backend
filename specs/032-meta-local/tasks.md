# Responsables del bloque B3

- [ ] T1 · Avisos. Receptor, migraciones de webhooks, resolución de canal, declaración de campaña, lectura de errores y procesamiento de Lead Ads. R1 con sus pruebas.
- [ ] T2 · Pixel. Migraciones y servicios de anuncios, actualización de la comprobación de campaña, lecturas y pruebas R2.
- [ ] T3 · Conversiones. Adaptador de salida de captación y pruebas R3, incluida la protección de los datos y los reintentos.
- [ ] T4 · Principal. Integración de los contratos y del cliente HTTP, configuración y composición de la API, simulador, verificación HTTP y Maestro. R4 y pruebas conjuntas de R1 a R3.
- [ ] T5 · Revisor independiente. Revisar el conjunto y registrar los hallazgos antes de la verificación.
- [ ] T6 · Verificador independiente. Verificación y E2E del arnés con base efímera, revisión de trazas y comprobantes.
- [ ] T7 · Principal. Evidencia y pedido local en rama separada para revisión del dueño.

Las piezas independientes se desarrollan en carpetas propias. Los turnos pesados se serializan con pesado.sh. La integración se hace en la rama de ensayo sin fusionar.
