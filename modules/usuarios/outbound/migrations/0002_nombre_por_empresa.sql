-- Issue #3: cada empresa guarda su propio nombre para la persona, en su membresía. Antes el nombre era uno solo
-- (usuarios.usuarios.nombre) y una empresa veía el que puso otra.
--
-- Para copiar los nombres de hoy, el dueño de la tabla deja de estar sujeto a la seguridad por fila solo dentro de esta
-- migración (NO FORCE): con FORCE, sin empresa fijada, no vería ninguna fila y la copia no haría nada. Al final se
-- vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias.
ALTER TABLE usuarios.membresias NO FORCE ROW LEVEL SECURITY;

ALTER TABLE usuarios.membresias ADD COLUMN nombre text;

UPDATE usuarios.membresias m
SET nombre = u.nombre
FROM usuarios.usuarios u
WHERE u.id = m.usuario_id;

ALTER TABLE usuarios.membresias
    ALTER COLUMN nombre SET NOT NULL,
    ADD CONSTRAINT membresias_nombre_largo CHECK (char_length(nombre) BETWEEN 2 AND 120);

ALTER TABLE usuarios.membresias FORCE ROW LEVEL SECURITY;

COMMENT ON COLUMN usuarios.usuarios.nombre IS
    'Nombre con que se registró la persona. No se muestra a las empresas: cada una usa usuarios.membresias.nombre.';
