-- Spec 023 (aprobar y publicar, decisiones del dueño del 2026-12-17): lo que necesita Coordinación para decidir. La 0001 a la 0005
-- no se editan. Diferencias con el diseño (docs/bd/), cada una por una regla de la spec:
--   1. publicaciones.enviada_a_aprobar_en: cuándo quedó por aprobar (la `enviada_en` obligatoria de cada revisión). La llena el
--      agente al dejarla por aprobar; las que ya estaban por aprobar toman su `creado_en`.
--   2. publicacion_revisiones: una sola decisión por envío (índice único por publicación y `enviada_en`, 023-R4) y la nota
--      obligatoria al devolver (CHECK, 023-R3). Sigue sin UPDATE ni DELETE para crm_app: es un registro.
--   3. aprobacion_formatos lleva `requiere`: sin ella, apagar una regla pediría DELETE. Sin fila, el formato toma su valor inicial
--      (flyer, leads y reel pasan por Coordinación): la fila solo se escribe cuando Coordinación cambia la regla (023-R6).
--   4. aprobacion_reglas (tabla nueva, P16-A): el interruptor «Revisar todo» de cada empresa.

ALTER TABLE publicaciones.publicaciones NO FORCE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicaciones ADD COLUMN enviada_a_aprobar_en timestamptz;
UPDATE publicaciones.publicaciones SET enviada_a_aprobar_en = creado_en WHERE estado <> 'borrador';
ALTER TABLE publicaciones.publicaciones FORCE ROW LEVEL SECURITY;
GRANT UPDATE (enviada_a_aprobar_en) ON publicaciones.publicaciones TO crm_app;

-- Como en la 0005, sin FORCE mientras se agregan el índice y los CHECK (con FORCE y sin empresa fijada, el dueño no vería filas) y
-- luego se vuelve a poner. Si alguna fila vieja no cumple, la migración falla entera y no cambia nada.
ALTER TABLE publicaciones.publicacion_revisiones NO FORCE ROW LEVEL SECURITY;
CREATE UNIQUE INDEX publicacion_revisiones_una_por_envio
    ON publicaciones.publicacion_revisiones (empresa_id, publicacion_id, enviada_en);
ALTER TABLE publicaciones.publicacion_revisiones
    ADD CONSTRAINT publicacion_revisiones_devuelta_con_nota
    CHECK (decision <> 'devuelta' OR btrim(coalesce(nota, '')) <> '');
ALTER TABLE publicaciones.publicacion_revisiones
    ADD CONSTRAINT publicacion_revisiones_nota_largo CHECK (char_length(nota) <= 1000);
ALTER TABLE publicaciones.publicacion_revisiones FORCE ROW LEVEL SECURITY;

-- Qué formatos pasan siempre por Coordinación, por empresa.
CREATE TABLE publicaciones.aprobacion_formatos (
    empresa_id uuid    NOT NULL CONSTRAINT aprobacion_formatos_empresa REFERENCES empresas.empresas (id),
    formato    text    NOT NULL CONSTRAINT aprobacion_formatos_formato_valido
                       CHECK (formato IN ('carrusel', 'imagen', 'flyer', 'leads', 'reel')),
    requiere   boolean NOT NULL,
    CONSTRAINT aprobacion_formatos_pk PRIMARY KEY (empresa_id, formato)
);

-- «Revisar todo»: con él encendido, todo pasa por Coordinación; al apagarlo vuelven los formatos que había.
CREATE TABLE publicaciones.aprobacion_reglas (
    empresa_id   uuid    NOT NULL CONSTRAINT aprobacion_reglas_empresa REFERENCES empresas.empresas (id),
    revisar_todo boolean NOT NULL,
    CONSTRAINT aprobacion_reglas_pk PRIMARY KEY (empresa_id)
);

ALTER TABLE publicaciones.aprobacion_formatos ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.aprobacion_formatos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.aprobacion_formatos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE publicaciones.aprobacion_reglas ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.aprobacion_reglas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.aprobacion_reglas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Sin DELETE: cambiar una regla es cambiar su valor.
GRANT SELECT, INSERT ON publicaciones.aprobacion_formatos, publicaciones.aprobacion_reglas TO crm_app;
GRANT UPDATE (requiere) ON publicaciones.aprobacion_formatos TO crm_app;
GRANT UPDATE (revisar_todo) ON publicaciones.aprobacion_reglas TO crm_app;
