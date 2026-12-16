-- Spec 012: la clave de plantilla con la que el servicio `render` identifica la marca (escuela_renaser, renaser_consulting,
-- kellin_merma). Decisión del dueño el 2026-12-15. Opcional: sin ella, la marca no usa plantillas y va solo con imagen de
-- IA. El dominio (PlantillaRender) valida la forma; aquí la base la repite: de 2 a 40 minúsculas, números o _.
-- La 0004 está reservada por otra sesión.
ALTER TABLE empresas.marcas
    ADD COLUMN plantilla_render text
    CONSTRAINT marcas_plantilla_render_forma CHECK (plantilla_render ~ '^[a-z0-9_]{2,40}$');
