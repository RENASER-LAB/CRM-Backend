-- Spec 026: otros módulos (recordatorios y confirmaciones de la fase 5) encolan una plantilla de WhatsApp como mensaje del
-- `sistema`, para que el bot la envíe por la misma cola de salida que los mensajes del equipo. Dos cambios en `mensajes`:
--  1. `mensajes_solo_equipo` también deja que un mensaje del sistema lleve el estado de su entrega (lo confirma el bot); sigue sin
--     autor ni `desde`, que son solo del equipo. Un mensaje del contacto o de la IA sigue sin estado de entrega.
--  2. `variables`: los valores con que se llena la plantilla (`{{1}}`, `{{2}}`…), en orden, como un arreglo JSON de textos. Las aplica
--     el bot al enviar. Solo un mensaje de tipo plantilla las lleva.
-- La 0001 no se toca (otras bases ya la corrieron). El cambio relaja una restricción y suma una columna nula: no reescribe datos.
ALTER TABLE conversaciones.mensajes DROP CONSTRAINT mensajes_solo_equipo;
ALTER TABLE conversaciones.mensajes ADD CONSTRAINT mensajes_solo_equipo CHECK (
    autor_tipo = 'equipo'
    OR (autor_id IS NULL AND desde IS NULL AND (estado_entrega IS NULL OR autor_tipo = 'sistema')));

ALTER TABLE conversaciones.mensajes
    ADD COLUMN variables jsonb
    CONSTRAINT mensajes_variables CHECK (
        variables IS NULL OR (tipo = 'plantilla' AND jsonb_typeof(variables) = 'array' AND jsonb_array_length(variables) <= 20));
