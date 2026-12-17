-- Spec 026: clave de idempotencia en `EncolarPlantilla` (D13), un permiso de más que se quita y un índice que ahora sí sirve.
--  1. `mensajes.clave_sistema`: la clave con que quien encola una plantilla reconoce su pedido (p. ej. «recordatorio:cita-123»). Solo
--     un mensaje del `sistema` la lleva, y es única por empresa: el mismo (empresa, clave) es el mismo mensaje, aunque dos pedidos
--     lleguen a la vez (el segundo choca con el índice y lee el id del primero). Va en su propia columna y no en `id_externo`: esa es
--     de los `wamid` que traen Meta y el bot, y mezclarlas haría chocar una clave con un id de WhatsApp. Es nula en todo lo anterior.
--  2. `canales`: la 0001 le dio a `crm_app` INSERT sobre toda la tabla, y la 0003 le sumó `integracion_id`, `cuenta_anuncios_id` y
--     `version`, que son de la pieza de Meta (spec 026, A17). Se le quita y se le da solo INSERT de las columnas que la app inserta;
--     el resto (`estado`, `creado_en`, `version`…) toman su valor por defecto.
--  3. `canales_por_marca` (0003) decía servir a `ConsultaCanales::de_marca`, pero esa consulta ordena por `nombre, id` y el índice iba
--     por `plataforma, nombre`: no le servía. Se rehace con las columnas del filtro y del orden (la lista de `GET …/canales`, que
--     ordena por plataforma, filtra por poco y está acotada a 200, no lo necesita).
-- La 0001 a la 0004 no se tocan (otras bases ya las corrieron). Suma una columna nula: no reescribe datos.
ALTER TABLE conversaciones.mensajes
    ADD COLUMN clave_sistema text
    CONSTRAINT mensajes_clave_sistema CHECK (
        clave_sistema IS NULL OR (autor_tipo = 'sistema' AND char_length(clave_sistema) BETWEEN 1 AND 200));

CREATE UNIQUE INDEX mensajes_clave_sistema_unica
    ON conversaciones.mensajes (empresa_id, clave_sistema) WHERE clave_sistema IS NOT NULL;

REVOKE INSERT ON conversaciones.canales FROM crm_app;
GRANT INSERT (id, empresa_id, plataforma, nombre, id_externo, marca_id, requiere_autorizacion)
    ON conversaciones.canales TO crm_app;

-- Los canales de una marca, por nombre (lo que lee `ConsultaCanales::de_marca`: `WHERE empresa_id AND marca_id ORDER BY nombre, id`).
DROP INDEX conversaciones.canales_por_marca;
CREATE INDEX canales_por_marca ON conversaciones.canales (empresa_id, marca_id, nombre, id);
