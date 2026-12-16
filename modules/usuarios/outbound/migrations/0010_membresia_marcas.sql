-- Spec 019 (pieza D de la 013): las marcas que ve cada persona (ABAC). Sin marcas asignadas ve todas; con ellas, solo esas
-- (la regla está en `usuarios-domain`). La 0009 es de seguimiento y la 0008 está reservada para chats: los saltos se aceptan.
--
-- 1. membresias gana UNIQUE (empresa_id, id): su PK es solo `id`, y una clave foránea compuesta necesita una clave única
--    con las mismas columnas. No hay filas que reescribir ni relleno de datos, así que FORCE de la seguridad por fila no se
--    toca (a diferencia de la 0005).
-- 2. usuarios.membresia_marcas: una fila por (membresía, marca). Las dos claves foráneas incluyen empresa_id: la base
--    impide asignar una marca de otra empresa o a una persona de otra empresa. `asignada_por` es la persona que lo hizo
--    (vacío si fue un admin-plataforma sin persona enlazada).
-- 3. Seguridad por fila como el resto y mínimo privilegio: crm_app lee, asigna (INSERT) y quita (DELETE) una marca; no
--    hay nada que actualizar. Quitar una marca es borrar el vínculo (no a la persona) y queda en usuarios.auditoria.
ALTER TABLE usuarios.membresias ADD CONSTRAINT membresias_de_empresa UNIQUE (empresa_id, id);

CREATE TABLE usuarios.membresia_marcas (
    empresa_id   uuid        NOT NULL,
    membresia_id uuid        NOT NULL,
    marca_id     uuid        NOT NULL,
    asignada_por uuid        CONSTRAINT membresia_marcas_asignada_por REFERENCES usuarios.usuarios (id),
    asignada_en  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (empresa_id, membresia_id, marca_id),
    CONSTRAINT membresia_marcas_membresia FOREIGN KEY (empresa_id, membresia_id)
        REFERENCES usuarios.membresias (empresa_id, id),
    CONSTRAINT membresia_marcas_marca FOREIGN KEY (empresa_id, marca_id)
        REFERENCES empresas.marcas (empresa_id, id)
);

ALTER TABLE usuarios.membresia_marcas ENABLE ROW LEVEL SECURITY;
ALTER TABLE usuarios.membresia_marcas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON usuarios.membresia_marcas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

GRANT SELECT, INSERT, DELETE ON usuarios.membresia_marcas TO crm_app;
