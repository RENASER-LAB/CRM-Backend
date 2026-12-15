-- Spec 006: saber a qué empresas pertenece una persona costaba 4 viajes a la base en cada pedido (BEGIN, set_config,
-- SELECT y COMMIT). Esta función hace lo mismo en uno: fija app.usuario_id y lee, en una sola sentencia, así que
-- set_config(..., true) vale hasta el final de esa sentencia.
--
-- Es SECURITY INVOKER (el valor por defecto): corre con los derechos de quien la llama (crm_app), así que la política de
-- solo lectura `propias` sigue decidiendo qué filas se ven y la seguridad por fila no se salta. Una función SQL ejecuta
-- sus sentencias en orden, y la segunda ya ve el ajuste de la primera. Una persona bloqueada no tiene membresías.
CREATE FUNCTION usuarios.membresias_de(p_usuario uuid)
RETURNS TABLE (empresa_id uuid, rol text, activa boolean)
LANGUAGE sql VOLATILE
AS $$
    SELECT set_config('app.usuario_id', p_usuario::text, true);
    SELECT m.empresa_id, r.nombre, m.estado = 'activa'
    FROM usuarios.membresias m
    JOIN usuarios.roles r ON r.empresa_id = m.empresa_id AND r.id = m.rol_id
    JOIN usuarios.usuarios u ON u.id = m.usuario_id AND u.estado = 'activo'
    WHERE m.usuario_id = p_usuario;
$$;

-- Mínimo privilegio: PostgreSQL da EXECUTE a PUBLIC por defecto; solo crm_app la usa.
REVOKE EXECUTE ON FUNCTION usuarios.membresias_de(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION usuarios.membresias_de(uuid) TO crm_app;
