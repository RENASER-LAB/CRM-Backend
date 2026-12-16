-- Spec 017 (fase 3, chats): los permisos `chats:ver`, `chats:atender` y `chats:administrar`. Esta migración los suma al catálogo
-- (`kernel::Permiso` tiene los mismos códigos y una prueba de integración los compara) y los da a los roles base de las
-- empresas que ya existen, igual que la 0007 con los de contactos. El Administrador los recibe aunque la empresa sea
-- anterior a esta migración. El número 0006 es de la auditoría (pieza C) y el 0007 de contactos.
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales` (decisión del dueño, 2026-12-15): el
-- Administrador, los tres; Atención al cliente y Coordinación de marketing, `chats:ver` y `chats:atender`; Gerencia y
-- Marketing, solo `chats:ver`. `chats:administrar` (alta de números, plantillas y respuestas rápidas) es solo del Administrador
-- (decisión del dueño, 2026-12-16).
-- Los permisos que el Administrador ya hubiera ajustado en esas empresas no se tocan: solo se agregan estos dos códigos
-- nuevos, que nadie pudo haber quitado todavía.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('chats:ver', 'Ver los números y los chats de la empresa'),
    ('chats:atender', 'Tomar chats, responder, pasarlos, devolverlos al bot y resolverlos'),
    ('chats:administrar', 'Dar de alta y editar los números de WhatsApp, las plantillas y las respuestas rápidas');

-- Como en la 0005 y la 0007, el dueño de las tablas deja de estar sujeto a la seguridad por fila solo dentro de esta
-- migración (con FORCE y sin empresa fijada no vería ninguna fila de `roles` ni podría escribir en `rol_permisos`); al final
-- se vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias. Los nombres son los
-- de `ROLES_BASE` en `usuarios-domain`.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN ('chats:ver', 'chats:atender', 'chats:administrar')
WHERE r.es_sistema
  AND r.nombre IN ('Administrador', 'Gerencia', 'Marketing', 'Coordinación de marketing', 'Atención al cliente')
  AND (
      r.nombre = 'Administrador'
      OR p.codigo = 'chats:ver'
      OR (p.codigo = 'chats:atender' AND r.nombre IN ('Coordinación de marketing', 'Atención al cliente'))
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
