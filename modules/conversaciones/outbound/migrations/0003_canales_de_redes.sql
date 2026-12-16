-- Spec 026: `canales` pasa a ser la tabla del diseño (docs/bd/modelo.txt) para todas las plataformas. Suma la marca a la que sirve, si lo
-- que sale por el canal lo aprueba Coordinación, con qué autorización de Meta o TikTok se publica y qué cuenta de anuncios lo paga.
-- `integracion_id` y `cuenta_anuncios_id` NO llevan clave foránea: sus tablas son de otra pieza (la de publicaciones) y su dueño la
-- agrega cuando existan. `version` es para editar sin pisar a otra persona (el `PATCH` la exige).
--
-- La 0001 y la 0002 no se tocan (otras bases ya las corrieron). Como en la 0002, dentro de esta migración las tablas dejan de estar
-- sujetas a la seguridad por fila para el dueño (con FORCE y sin empresa fijada no vería ninguna fila para copiar la marca) y al
-- final se vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias.
ALTER TABLE conversaciones.canales NO FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.lineas_whatsapp NO FORCE ROW LEVEL SECURITY;

ALTER TABLE conversaciones.canales
    ADD COLUMN marca_id              uuid,
    ADD COLUMN requiere_autorizacion boolean NOT NULL DEFAULT false,
    ADD COLUMN integracion_id        uuid,
    ADD COLUMN cuenta_anuncios_id    uuid,
    ADD COLUMN version               integer NOT NULL DEFAULT 1 CONSTRAINT canales_version CHECK (version >= 1);

-- La marca es de la misma empresa: la clave foránea compuesta no deja apuntar a la de otra.
ALTER TABLE conversaciones.canales
    ADD CONSTRAINT canales_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id);

-- Lo que ya existe: la marca de cada línea de WhatsApp pasa a su canal. Hasta hoy `lineas_whatsapp.marca_id` no tenía clave foránea,
-- así que una marca que no existe se deja en el canal vacía (la clave foránea la rechaza; el bloque la salta) en vez de romper la
-- migración. La tabla `marcas` tiene seguridad por fila con FORCE y aquí no hay empresa fijada: por eso no se pregunta «existe»,
-- se deja que la clave foránea (que no pasa por la seguridad por fila) lo decida.
DO $$
DECLARE fila record;
BEGIN
    FOR fila IN SELECT empresa_id, canal_id, marca_id FROM conversaciones.lineas_whatsapp WHERE marca_id IS NOT NULL
    LOOP
        BEGIN
            UPDATE conversaciones.canales SET marca_id = fila.marca_id
            WHERE empresa_id = fila.empresa_id AND id = fila.canal_id;
        EXCEPTION WHEN foreign_key_violation THEN
            NULL;
        END;
    END LOOP;
END $$;

-- Los canales de una marca, por plataforma y nombre (lo que lee `ConsultaCanales::de_marca`).
CREATE INDEX canales_por_marca ON conversaciones.canales (empresa_id, marca_id, plataforma, nombre);

ALTER TABLE conversaciones.canales FORCE ROW LEVEL SECURITY;
ALTER TABLE conversaciones.lineas_whatsapp FORCE ROW LEVEL SECURITY;

-- Mínimo privilegio, por columna: la app edita lo que edita el Administrador (el nombre ya estaba en la 0001). Las columnas de la
-- integración y de la cuenta de anuncios no se escriben desde aquí: las asigna la pieza de Meta.
GRANT UPDATE (marca_id, estado, requiere_autorizacion, version) ON conversaciones.canales TO crm_app;
