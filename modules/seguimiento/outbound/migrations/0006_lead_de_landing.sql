-- Spec 027 (registro desde la landing). Cuatro datos más en `leads`, que docs/bd/modelo.txt recoge: `calificado` y `puntaje` (lo que
-- calculó el servidor con el cuestionario), `marca_id` (para qué marca se registró la persona: así un registro repetido encuentra la
-- oportunidad que alimentó, aunque haya sido una que ya estaba abierta) y `completado_en` (cuándo terminó el formulario: NULA = lead
-- incompleto, el de quien dejó sus datos y no terminó; el mismo `id_externo` lo completa después). Sin sus datos, `calificado`,
-- `puntaje` y `marca_id` son nulos en los leads anteriores. `completado_en` lleva `DEFAULT now()` a propósito: todo lead que se
-- inserte sin decirlo (los de «crear oportunidad», los de Meta, los ya existentes al migrar) nace completo; solo el registro de una
-- landing escribe NULL a propósito. Sin clave foránea en `marca_id` por ahora.
ALTER TABLE seguimiento.leads
    ADD COLUMN calificado    boolean,
    ADD COLUMN puntaje       integer,
    ADD COLUMN marca_id      uuid,
    ADD COLUMN completado_en timestamptz DEFAULT now();

-- Los leads solo se agregan y se leen, salvo completar uno incompleto: para eso, y nada más, `crm_app` puede cambiar `completado_en`,
-- `calificado` y `puntaje` de `leads` y la `respuesta` de `lead_respuestas` (una pregunta que ya estaba vale la última). El resto
-- (contacto, marca, id externo, datos originales, fecha de recibido…) no se puede cambiar, y nada se borra. La seguridad por fila
-- sigue igual.
GRANT UPDATE (completado_en, calificado, puntaje) ON seguimiento.leads TO crm_app;
GRANT UPDATE (respuesta) ON seguimiento.lead_respuestas TO crm_app;
