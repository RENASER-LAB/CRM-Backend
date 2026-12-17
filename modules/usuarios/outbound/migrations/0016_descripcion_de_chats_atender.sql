-- El chatbot va aparte (decisión del dueño, 2026-12-16): «devolverlos al bot» ya no es algo que `chats:atender` permita. La descripción del
-- permiso vive en dos lugares que una prueba compara (`kernel::Permiso` y `usuarios.permisos`): el catálogo de Rust ya dice lo nuevo y esta
-- migración pone el mismo texto en la base. Solo cambia la descripción; el código del permiso y los roles que lo tienen no se tocan.
-- La numeración salta de la 0010 a la 0016 a propósito: de la 0011 a la 0014 están reservadas y la 0015 es de las invitaciones.
UPDATE usuarios.permisos
SET descripcion = 'Tomar chats, responder, pasarlos y resolverlos'
WHERE codigo = 'chats:atender';
