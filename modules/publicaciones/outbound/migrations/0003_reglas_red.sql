-- Spec 012, T6, plan §P7 (aprobado el 2026-12-15): el tope de hashtags y de caracteres lo decide cada cliente, por marca, red y
-- formato (el flyer usa otros topes que el carrusel). Tabla nueva: no está en docs/bd/. Una fila por (marca, red, formato).
-- Los valores de Renaser que hoy usa n8n se siembran aparte, como datos de la empresa, no en una migración.
CREATE TABLE publicaciones.reglas_red (
    empresa_id     uuid     NOT NULL CONSTRAINT reglas_red_empresa REFERENCES empresas.empresas (id),
    marca_id       uuid     NOT NULL,
    plataforma     text     NOT NULL CONSTRAINT reglas_red_plataforma_valida
                            CHECK (plataforma IN ('instagram', 'facebook', 'tiktok')),
    formato        text     NOT NULL CONSTRAINT reglas_red_formato_valido
                            CHECK (formato IN ('carrusel', 'imagen', 'flyer')),
    -- Cero es válido: un cliente puede no querer hashtags en una red.
    max_hashtags   smallint NOT NULL CONSTRAINT reglas_red_hashtags_no_negativos CHECK (max_hashtags >= 0),
    max_caracteres integer  NOT NULL CONSTRAINT reglas_red_caracteres_positivos CHECK (max_caracteres >= 1),
    CONSTRAINT reglas_red_pk PRIMARY KEY (empresa_id, marca_id, plataforma, formato),
    CONSTRAINT reglas_red_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id)
);

ALTER TABLE publicaciones.reglas_red ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.reglas_red FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.reglas_red
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Se crea y se cambian sus topes (la clave no cambia); sin DELETE: dejar de usar una red es poner su tope en cero.
GRANT SELECT, INSERT ON publicaciones.reglas_red TO crm_app;
GRANT UPDATE (max_hashtags, max_caracteres) ON publicaciones.reglas_red TO crm_app;
