-- El chatbot va aparte (decisión del dueño, 2026-12-16; AGENTS.md): lo lleva él fuera de este repositorio y conectarlo es a futuro. Esta
-- migración quita de `seguimiento` el autor `bot` de las interacciones, que solo existía para que el bot anotara lo que le dijo a la persona
-- (el puerto `RegistrarInteraccionDelBot` de `seguimiento-api`, retirado en la misma pieza).
--  1. Solo las interacciones que ya estaban guardadas con autor `bot` pasan a `equipo` (el único autor que queda), sin persona (`autor_id` nulo,
--     como estaban) y con el texto precedido de «(mensaje automático) »: así el historial sigue diciendo que no lo escribió una persona del equipo y nadie
--     lee un texto del bot como si fuera de alguien. Si con el prefijo pasara de 2 000 caracteres, se recorta el final del texto. Ninguna de
--     ellas marcó nunca la atención de su oportunidad, y esta migración tampoco toca `atendido_en`. Las filas que ya eran de `equipo`
--     (con o sin `autor_id`, como las notas del sistema que escribe la landing) no se convierten ni se borran, y no se exige `autor_id`.
--  2. `autor_tipo` solo admite `equipo`, y la restricción `interacciones_bot_sin_persona` (que nombraba al bot) se va.
-- Las anteriores no se tocan (otras bases ya las corrieron). Como en la 0002 de chats, dentro de esta migración la tabla deja de estar
-- sujeta a la seguridad por fila para el dueño (con FORCE y sin empresa fijada no vería ninguna fila para convertir) y al final se vuelve a
-- poner FORCE. `crm_app` sigue solo con SELECT e INSERT en `interacciones`: nada cambia en sus privilegios. La migración corre en una
-- transacción: si algo falla, nada queda a medias.
ALTER TABLE seguimiento.interacciones NO FORCE ROW LEVEL SECURITY;

UPDATE seguimiento.interacciones
SET autor_tipo = 'equipo', texto = left('(mensaje automático) ' || texto, 2000)
WHERE autor_tipo = 'bot';

ALTER TABLE seguimiento.interacciones DROP CONSTRAINT interacciones_bot_sin_persona;
ALTER TABLE seguimiento.interacciones DROP CONSTRAINT interacciones_autor_tipo_check;
ALTER TABLE seguimiento.interacciones
    ADD CONSTRAINT interacciones_autor_valido CHECK (autor_tipo IN ('equipo'));

ALTER TABLE seguimiento.interacciones FORCE ROW LEVEL SECURITY;

-- El comentario que dejó la 0007 en `autor_id` nombraba al bot: queda sin él.
COMMENT ON COLUMN seguimiento.interacciones.autor_id IS
    'Persona del equipo que la registró (usuarios.usuarios); nula si la escribió el sistema. La base solo exige que exista: un admin de plataforma puede no ser miembro de la empresa.';
