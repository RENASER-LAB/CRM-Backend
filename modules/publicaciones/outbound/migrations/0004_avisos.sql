-- Spec 012 «Aclarado» 18: lo que el agente deja dicho para quien aprueba. Una lámina que no pasó el control de calidad tras
-- el reintento se entrega por aprobar CON AVISO (no se descarta), y los avisos blandos (caption más largo que el tope de la
-- red, promesa prohibida, datos por completar, hashtags de menos, cita sin verificar) se guardan con la publicación para
-- que Coordinación los vea al abrirla.
--
-- Diferencia con docs/bd: el diseño no tiene esta tabla (n8n guardaba los avisos dentro de `qa.warnings`, un jsonb de la
-- variante). Se prefirió una tabla propia a una columna jsonb: se lee y se cuenta sin abrir el jsonb y el código del aviso
-- queda a la vista. Va por RLS como las demás y es un registro: crm_app solo lee y agrega.
CREATE TABLE publicaciones.publicacion_avisos (
    empresa_id     uuid        NOT NULL,
    publicacion_id uuid        NOT NULL,
    -- La posición del aviso dentro de la publicación (desde 1). Con ella, entregar dos veces la misma publicación no
    -- duplica los avisos (INSERT … ON CONFLICT DO NOTHING).
    orden          smallint    NOT NULL CONSTRAINT publicacion_avisos_orden_desde_1 CHECK (orden >= 1),
    -- La lámina a la que se refiere; vacío si es de toda la publicación.
    lamina_orden   smallint    CONSTRAINT publicacion_avisos_lamina_desde_1 CHECK (lamina_orden >= 1),
    codigo         text        NOT NULL CONSTRAINT publicacion_avisos_codigo_largo CHECK (char_length(codigo) BETWEEN 1 AND 60),
    mensaje        text        NOT NULL CONSTRAINT publicacion_avisos_mensaje_largo CHECK (char_length(mensaje) BETWEEN 1 AND 1000),
    creado_en      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT publicacion_avisos_pk PRIMARY KEY (empresa_id, publicacion_id, orden),
    CONSTRAINT publicacion_avisos_publicacion FOREIGN KEY (empresa_id, publicacion_id)
        REFERENCES publicaciones.publicaciones (empresa_id, id)
);

ALTER TABLE publicaciones.publicacion_avisos ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_avisos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.publicacion_avisos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: solo leer y agregar; nunca cambiar ni borrar un aviso.
GRANT SELECT, INSERT ON publicaciones.publicacion_avisos TO crm_app;
