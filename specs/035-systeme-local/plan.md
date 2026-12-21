# 035 · Plan local de Systeme.io

Rama `feature/b5-systeme` · Base `27789ce` · [Especificación](spec.md) · 19 de diciembre de 2026.

**Ricardo aprobó el artefacto el 19 de diciembre de 2026 para el ensayo local, incluidas las dos funciones opcionales y la persistencia del montaje y mapeo.** Se propone conservar la fuente sin reserializar, revisar la página y montar la última versión aprobada. Abarca la pieza T12 de la [024](../024-campanas-landings-leads/tareas.md) y su integración con el registro. Ver [decisiones técnicas](research.md), [datos](data-model.md), [contrato](contracts/http.md) y [ensayo](quickstart.md).

## Decisiones que incluye la aprobación

- Ensayo local sobre la rama de integración de fase 5. El ZIP de B5 acepta archivos almacenados y DEFLATE. Habilitar `multipart` de Axum y `deflate-flate2-zlib-rs` de zip con las dependencias indicadas en la investigación. La 024 ya aprobó scraper y lol_html.
- Una migración de campañas para `landings.montaje_aprobado`. Sin tablas nuevas. B4 conserva `ajustes`. Al aprobar una generada se retira el montaje anterior. Las ediciones y generaciones en curso lo conservan.
- Cuando hay selector se confirman todas las opciones de la página contra la agenda completa del evento. Si hay día de campaña se exige mencionarlo. Durante la revisión, ofrecer otros días del evento genera un aviso. La inscripción respeta el día elegido y conserva la atribución. Sin selector se conserva B1, incluida la fecha opcional de 024-R5.

## Diseño y pruebas por recorrido

1. **R1.** Ampliar `modules/campanas/inbound` y `application/src/use_cases/comandos.rs`. El adaptador de salida inspecciona el paquete antes de guardar mediante archivos. HTML UTF-8 hasta 5 MiB. ZIP hasta 30 MiB, 100 MiB descomprimidos y 500 entradas, según 024 §7. Contar bytes reales, limitar por entrada y total, rechazar enlaces, rutas absolutas, segmentos inseguros, duplicados ambiguos y archivos ilegibles. Leer sin extraer al disco. Mantener separada la lista del kit de `outbound/src/paquete.rs`. Probar límites, campos repetidos y conservación del original.
2. **R2.** El adaptador lee texto visible, campos y selector con scraper. El dominio de campañas contrasta los datos con la agenda de `eventos_api::LeerSesiones` y el cuestionario. La revisión sustituye el resultado fijo de `comandos.rs:623-640` solo para subidas. Usar el contrato `ia_api::ServicioIa` con un doble local. La IA recibe contenido como datos, sin credenciales, y sus citas se verifican antes de agregar hallazgos. Un fallo no acredita una revisión limpia. Probar fechas, día, campos, formulario, textos ausentes, caída del doble y revisión tardía.
3. **R3 y R4.** Consultas y comandos separados en campañas. Persistir revisión y hallazgos de forma atómica. Descartar con autorización y auditoría. Revalidar agenda, huella, bloqueos y mapeo antes de aprobar. Probar otra empresa, otra marca, simultaneidad, descarte prohibido y ambas vías de aprobación. Mantener los rechazos de la base y verificar el aislamiento con `crm_app`.
4. **R5.** En `campanas/outbound` montar con lol_html sobre los bytes aprobados. Usar una representación estable del mapa y escapar los datos según su contexto. Comparar hashes y verificar que las inserciones no alteran el resto. En `campanas/api` y `captacion` validar la opción con el mapa y agenda antes de registrar. Reutilizar la validación de consentimiento, medición y recuperación de B1. Probar reenvío, sesión retirada y ausencia de consentimiento.
5. **R6.** Aplicar el contrato en `apps/api`, hojas de prueba HTTP, OpenAPI y E2E durante el turno coordinado. Medir viajes de cada ruta en dos corridas y comprobar que los topes previos se mantienen. Verificar la convivencia de la edición, generación, montaje y Pixel. Probar el navegador con servicios locales y tráfico externo bloqueado.

## Constitución y límites

La [constitución](../../.specify/memory/constitution.md) y las reglas de arquitectura se revisaron antes y después del diseño. Los puertos pertenecen al núcleo. Solo adaptadores autorizados acceden a otras API. Toda operación externa se hace fuera de una transacción. Acotar procesamiento de archivos y tiempos de espera. Se mantienen los permisos por empresa y marca, CQRS, consultas parametrizadas y auditoría sin datos personales. Los cambios compartidos se coordinan con el agente principal. El dueño aprueba el plan y cualquier variación visible. Las pruebas y la revisión independiente siguen pendientes.
