-- Issue #49, punto 3 (spec 019 y 028): leer las marcas que ve una persona costaba 4 viajes a la base en cada pedido de chats,
-- seguimiento, publicaciones, ventas y eventos (BEGIN, set_config, SELECT y COMMIT), y la lista de asesores de un chat los
-- repetía por cada asesor. Aquí se hacen dos cosas, sin tocar las migraciones anteriores (la 0021 es de otro módulo):
--
-- 1. usuarios.membresias_de devuelve también las marcas asignadas de cada membresía, en el mismo viaje que ya hacía para
--    reconocer a quien inicia sesión. Con el rol (que ya devuelve) alcanza para decidir si ve todas o solo algunas; el
--    Administrador, Gerencia y quien no tiene marcas asignadas ya no necesitan otra lectura. Cambia el tipo de lo que
--    devuelve, así que se reemplaza, como hizo la 0005. Para que la lea con solo app.usuario_id fijado hace falta una política
--    de SOLO LECTURA sobre membresia_marcas, como `propias` (0003) en membresias y `de_mis_roles` (0005) en rol_permisos.
-- 2. usuarios.marcas_de_personas: el rol y las marcas asignadas de varias personas de UNA empresa en un solo viaje (en vez de
--    BEGIN, set_config, SELECT y COMMIT), con el mismo truco de la 0004: fija app.empresa_id y lee en una sola sentencia, así
--    que set_config(..., true) vale hasta el final de esa sentencia. Sirve para una persona y para el lote de asesores.
--
-- Lo que no se hace aquí: quitar las marcas archivadas. Que una marca esté activa lo sabe `empresas`, y ARCH-04 prohíbe leer sus
-- tablas desde este módulo; ese filtro sigue haciéndose con la API pública de empresas, y solo a quien tiene marcas asignadas.
--
-- Las dos funciones son SECURITY INVOKER (el valor por defecto): corren con los derechos de crm_app, así que la seguridad por
-- fila sigue decidiendo qué filas se ven.

CREATE POLICY propias ON usuarios.membresia_marcas FOR SELECT
    USING (EXISTS (
        SELECT 1 FROM usuarios.membresias m
        WHERE m.empresa_id = membresia_marcas.empresa_id
          AND m.id = membresia_marcas.membresia_id
          AND m.usuario_id = NULLIF(current_setting('app.usuario_id', true), '')::uuid
    ));

DROP FUNCTION usuarios.membresias_de(uuid);

CREATE FUNCTION usuarios.membresias_de(p_usuario uuid)
RETURNS TABLE (empresa_id uuid, rol text, activa boolean, permisos text[], marcas uuid[])
LANGUAGE sql VOLATILE
AS $$
    SELECT set_config('app.usuario_id', p_usuario::text, true);
    SELECT m.empresa_id, r.nombre, m.estado = 'activa',
           ARRAY(
               SELECT rp.permiso_codigo FROM usuarios.rol_permisos rp
               WHERE rp.empresa_id = m.empresa_id AND rp.rol_id = m.rol_id
               ORDER BY rp.permiso_codigo
           ),
           ARRAY(
               SELECT mm.marca_id FROM usuarios.membresia_marcas mm
               WHERE mm.empresa_id = m.empresa_id AND mm.membresia_id = m.id
               ORDER BY mm.marca_id
           )
    FROM usuarios.membresias m
    JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
    JOIN usuarios.usuarios u ON u.id = m.usuario_id AND u.estado = 'activo'
    WHERE m.usuario_id = p_usuario;
$$;

REVOKE EXECUTE ON FUNCTION usuarios.membresias_de(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION usuarios.membresias_de(uuid) TO crm_app;

-- Una fila por persona de la empresa que está en la lista: su rol (por nombre) y sus marcas asignadas, ordenadas. Quien no es de
-- la empresa no sale (la seguridad por fila no la deja ver): es lo que usa el servicio para negarle todas.
CREATE FUNCTION usuarios.marcas_de_personas(p_empresa uuid, p_usuarios uuid[])
RETURNS TABLE (usuario_id uuid, rol text, marcas uuid[])
LANGUAGE sql VOLATILE
AS $$
    SELECT set_config('app.empresa_id', p_empresa::text, true);
    SELECT m.usuario_id, r.nombre,
           ARRAY(
               SELECT mm.marca_id FROM usuarios.membresia_marcas mm
               WHERE mm.empresa_id = m.empresa_id AND mm.membresia_id = m.id
               ORDER BY mm.marca_id
           )
    FROM usuarios.membresias m
    JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
    WHERE m.empresa_id = p_empresa AND m.usuario_id = ANY(p_usuarios);
$$;

REVOKE EXECUTE ON FUNCTION usuarios.marcas_de_personas(uuid, uuid[]) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION usuarios.marcas_de_personas(uuid, uuid[]) TO crm_app;
