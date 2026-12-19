# Plan de la 033 · Revisión local

`feature/b4-revision` · 19 de diciembre de 2026 · [Especificación](spec.md). Ricardo aprobó B4 y B5 en local el 19 de diciembre según confirmó el agente principal. La aceptación visual queda separada.

## Resumen y contexto técnico

En el workspace Rust existente el generador de 031 reúne los recursos autorizados, prepara una propuesta y sondea los archivos que efectivamente empaqueta. PostgreSQL 18 conserva la cola, los permisos y los archivos de campaña. El proyecto sigue usando su cliente HTTP y servicios públicos. La prueba rápida usa un simulador local. La comprobación visual completa necesita 036.

## Constitución y estructura

El dominio decide controles puros. La aplicación conduce las rondas. Los adaptadores leen archivos, consultan módulos por sus API, procesan imágenes e invocan servicios sin reservar conexiones a la base. Se mantienen CQRS, el usuario sin privilegios, el aislamiento por empresa y la denegación por defecto. No se crean crates propios ni se modifica la arquitectura. El agente principal dio turno en esta rama para Cargo, campañas y la composición de render. Con 034 se acordó la integración de selección, fotos y ajustes. Con 035 se coordinó la lectura pública del ZIP. Cada pieza prueba sus cambios y el verificador independiente revisa la integración.

| Historia | Implementación y prueba |
| --- | --- |
| H1 · R1–R4 | Ampliar `modules/generador/outbound/src/paquete.rs` con las decisiones en `domain/src/revision/` sobre los archivos finales. Reutilizar la calificación de campañas. Comprobar cada bloqueo y aviso, envíos parciales y completos, pérdida de reserva y fallo HTTP. Se conserva la lectura de R25, R26 y R38 acordada en la spec. |
| H4 · R11 | Medir los PNG con `image` en el adaptador y comparar el original y el ejemplo generado por vista con reloj, tipografías y dimensiones fijas. Documentar umbral, regiones aprobadas con fecha y porcentaje de píxeles distintos fuera de ellas. Hacer fallar con un cambio visible. |
| H2 · R5–R7 | Leer el catálogo de referencias por anuncios y la última página de la marca por campañas. Capturar solo ejemplos autorizados y contrastar la ficha con y sin molde. Probar bloqueo de URL, duplicado y marca ajena. |
| H3 · R8–R10 | Acotar al diseñador de ensayo, validar sus propuestas con el kit y usar un juez de ensayo independiente. Aplicar hasta dos correcciones, conservar el último resultado válido y probar corte, cupo y respuesta inválida. |
| H5 · R12 | Optimizar en el adaptador con tiempo y tamaño limitados. Probar orden, póster y autorización. Servir solo los recursos válidos del paquete autorizado. |

## Entregables y control de complejidad

[Datos](data-model.md), [fuentes](research.md), [pedido](contracts/generador.md), [contrato de render](contrato.md) y [comprobaciones](quickstart.md). Sin excepciones nuevas a la constitución. No se acredita un control obligatorio sin medición. No se habilitan fuentes externas ni una ruta de pago.
