-- Spec 013, pieza A: permisos por rol. Las reglas de acceso preguntan por un permiso, no por el nombre del rol, y el
-- Administrador de cada empresa ajusta los permisos de los otros cuatro roles base.
--
-- 1. usuarios.permisos: el catálogo global y fijo. Lo llena esta migración con los mismos códigos de `kernel::Permiso`
--    (una prueba de integración los compara). Cada fase siguiente suma los suyos en su propia migración, y esa
--    migración también se los da al rol Administrador de las empresas que ya existen.
-- 2. usuarios.roles.version: control de edición de los permisos del rol (nadie gana «por ser el último»).
-- 3. usuarios.rol_permisos: qué permisos tiene cada rol de cada empresa, con seguridad por fila como el resto.
-- 4. Los permisos iniciales de las empresas que ya existen, que reproducen las reglas de hoy: el Administrador tiene
--    todos; los otros cuatro roles base ven (personas, roles y marcas) y, salvo Atención al cliente, también piden y ven
--    publicaciones (decisión del dueño, 2026-12-15).
-- 5. usuarios.membresias_de devuelve también los permisos del rol, en el mismo viaje (spec 006: sin sentencias de más).

CREATE TABLE usuarios.permisos (
    codigo      text PRIMARY KEY CHECK (codigo ~ '^[a-z_]+:[a-z_]+$'),
    descripcion text NOT NULL CHECK (char_length(descripcion) BETWEEN 3 AND 200)
);

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('personas:ver', 'Ver las personas de la empresa'),
    ('personas:manejar', 'Agregar personas, cambiarles el rol y suspenderlas'),
    ('roles:ver', 'Ver los roles y sus permisos'),
    ('roles:manejar', 'Cambiar los permisos de los roles'),
    ('marcas:ver', 'Ver las marcas de la empresa'),
    ('marcas:manejar', 'Crear y cambiar las marcas, y asignarlas a las personas'),
    ('auditoria:ver', 'Ver la auditoría de la empresa'),
    ('invitaciones:manejar', 'Invitar personas por correo, reenviar y anular invitaciones'),
    ('publicaciones:pedir', 'Pedir publicaciones al agente, por persona o por IA'),
    ('publicaciones:ver', 'Ver las publicaciones y su estado');

ALTER TABLE usuarios.roles ADD COLUMN version integer NOT NULL DEFAULT 1 CHECK (version >= 1);

CREATE TABLE usuarios.rol_permisos (
    empresa_id     uuid NOT NULL,
    rol_id         uuid NOT NULL,
    permiso_codigo text NOT NULL CONSTRAINT rol_permisos_permiso REFERENCES usuarios.permisos (codigo),
    PRIMARY KEY (empresa_id, rol_id, permiso_codigo),
    -- El rol tiene que ser de la misma empresa: la clave incluye empresa_id.
    CONSTRAINT rol_permisos_rol FOREIGN KEY (empresa_id, rol_id) REFERENCES usuarios.roles (empresa_id, id)
);

-- Permisos iniciales de las empresas que ya existen. Como en la 0002, el dueño de la tabla deja de estar sujeto a la
-- seguridad por fila solo dentro de esta migración (con FORCE y sin empresa fijada no vería ninguna fila de `roles`); al
-- final se vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias. Los
-- nombres son los de `ROLES_BASE` en `usuarios-domain`.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON
    r.nombre = 'Administrador'
    OR p.codigo IN ('personas:ver', 'roles:ver', 'marcas:ver')
    OR (r.nombre <> 'Atención al cliente' AND p.codigo IN ('publicaciones:pedir', 'publicaciones:ver'))
WHERE r.es_sistema
  AND r.nombre IN ('Administrador', 'Gerencia', 'Marketing', 'Coordinación de marketing', 'Atención al cliente');

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;

-- Candado por empresa, igual que roles y membresías.
ALTER TABLE usuarios.rol_permisos ENABLE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON usuarios.rol_permisos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Al iniciar sesión todavía no se sabe la empresa del pedido: como con `propias` y `de_mis_empresas` (0003), una política
-- de SOLO LECTURA deja ver los permisos de los roles que la persona tiene en sus membresías. Sin app.usuario_id, nada.
CREATE POLICY de_mis_roles ON usuarios.rol_permisos FOR SELECT
    USING (EXISTS (
        SELECT 1 FROM usuarios.membresias m
        WHERE m.usuario_id = NULLIF(current_setting('app.usuario_id', true), '')::uuid
          AND m.empresa_id = rol_permisos.empresa_id
          AND m.rol_id = rol_permisos.rol_id
    ));

-- Mínimo privilegio: el catálogo solo se lee; quitar un permiso a un rol es borrar su fila y no hay nada que actualizar.
GRANT SELECT ON usuarios.permisos TO crm_app;
GRANT SELECT, INSERT, DELETE ON usuarios.rol_permisos TO crm_app;

-- membresias_de (0004) ahora devuelve los permisos del rol. Cambia el tipo de lo que devuelve, así que se reemplaza. La
-- subconsulta de permisos corre bajo la misma política de lectura (`de_mis_roles`): SECURITY INVOKER, como antes.
DROP FUNCTION usuarios.membresias_de(uuid);

CREATE FUNCTION usuarios.membresias_de(p_usuario uuid)
RETURNS TABLE (empresa_id uuid, rol text, activa boolean, permisos text[])
LANGUAGE sql VOLATILE
AS $$
    SELECT set_config('app.usuario_id', p_usuario::text, true);
    SELECT m.empresa_id, r.nombre, m.estado = 'activa',
           ARRAY(
               SELECT rp.permiso_codigo FROM usuarios.rol_permisos rp
               WHERE rp.empresa_id = m.empresa_id AND rp.rol_id = m.rol_id
               ORDER BY rp.permiso_codigo
           )
    FROM usuarios.membresias m
    JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
    JOIN usuarios.usuarios u ON u.id = m.usuario_id AND u.estado = 'activo'
    WHERE m.usuario_id = p_usuario;
$$;

REVOKE EXECUTE ON FUNCTION usuarios.membresias_de(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION usuarios.membresias_de(uuid) TO crm_app;
