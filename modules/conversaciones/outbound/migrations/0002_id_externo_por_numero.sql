-- Spec 017, decisión D13: el `id_externo` de un mensaje (el id de WhatsApp que ponen el bot o Meta) es único POR NÚMERO, no por
-- empresa. Antes, la cuenta de servicio de un número podía ocupar un id y, con el 409, sondear los ids de los otros números de la
-- empresa. Ahora cada mensaje lleva el `canal_id` de su chat y la clave única es (empresa_id, canal_id, id_externo).
--
-- La 0001 no se toca (otras bases ya la corrieron). Una clave foránea compuesta amarra el `canal_id` del mensaje al de su chat, así
-- que no pueden diferir. Como en las migraciones de usuarios, el dueño de las tablas deja de estar sujeto a la seguridad por
-- fila solo dentro de esta migración (con FORCE y sin empresa fijada no vería ninguna fila para rellenar la columna); al final se
-- vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias.
ALTER TABLE conversaciones.conversaciones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.mensajes NO FORCE ROW LEVEL SECURITY;

ALTER TABLE conversaciones.mensajes ADD COLUMN canal_id uuid;
UPDATE conversaciones.mensajes m SET canal_id = c.canal_id
FROM conversaciones.conversaciones c
WHERE c.empresa_id = m.empresa_id AND c.id = m.conversacion_id;
ALTER TABLE conversaciones.mensajes ALTER COLUMN canal_id SET NOT NULL;

-- Destino de la clave foránea compuesta: el chat con su número.
ALTER TABLE conversaciones.conversaciones
    ADD CONSTRAINT conversaciones_con_canal UNIQUE (empresa_id, id, canal_id);
ALTER TABLE conversaciones.mensajes
    ADD CONSTRAINT mensajes_canal_del_chat FOREIGN KEY (empresa_id, conversacion_id, canal_id)
        REFERENCES conversaciones.conversaciones (empresa_id, id, canal_id);

-- La clave única pasa a ser por número (conserva el nombre: el adaptador reconoce el choque por él).
ALTER TABLE conversaciones.mensajes DROP CONSTRAINT mensajes_externo_unico;
ALTER TABLE conversaciones.mensajes
    ADD CONSTRAINT mensajes_externo_unico UNIQUE (empresa_id, canal_id, id_externo);

ALTER TABLE conversaciones.conversaciones FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.mensajes FORCE ROW LEVEL SECURITY;
