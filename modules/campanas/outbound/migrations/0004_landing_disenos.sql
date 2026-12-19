-- 037 amplía X1. Un diseño nativo conserva la referencia al paquete de la campaña, sin duplicar sus bytes.
CREATE TABLE campanas.landing_disenos (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL REFERENCES empresas.empresas (id),
    campana_id  uuid        NOT NULL,
    archivo_id  uuid        NOT NULL,
    nombre      text        NOT NULL CHECK (char_length(nombre) BETWEEN 1 AND 200 AND nombre ~ '[^[:space:]]'),
    creado_por  uuid        NOT NULL REFERENCES usuarios.usuarios (id),
    creado_en   timestamptz NOT NULL DEFAULT now(),
    huella      text        NOT NULL CHECK (huella ~ '^[0-9a-f]{64}$'),
    CONSTRAINT landing_disenos_version UNIQUE (empresa_id, campana_id, archivo_id),
    CONSTRAINT landing_disenos_campana FOREIGN KEY (empresa_id, campana_id)
        REFERENCES campanas.campanas (empresa_id, id),
    CONSTRAINT landing_disenos_archivo FOREIGN KEY (empresa_id, archivo_id)
        REFERENCES archivos.archivos (empresa_id, id)
);
CREATE INDEX landing_disenos_recientes ON campanas.landing_disenos (empresa_id, campana_id, creado_en DESC, id DESC);
CREATE INDEX landing_disenos_por_archivo ON campanas.landing_disenos (empresa_id, archivo_id);
CREATE INDEX landing_disenos_por_autor ON campanas.landing_disenos (creado_por);

ALTER TABLE campanas.landing_disenos ENABLE ROW LEVEL SECURITY;
ALTER TABLE campanas.landing_disenos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON campanas.landing_disenos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
GRANT SELECT, INSERT ON campanas.landing_disenos TO crm_app;
