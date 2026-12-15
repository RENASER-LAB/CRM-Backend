-- Spec 015 (fase 3, contactos): los permisos `contactos:ver` y `contactos:manejar`. Esta migración los suma al catálogo
-- (`kernel::Permiso` tiene los mismos códigos y una prueba de integración los compara) y los da a los roles base de las
-- empresas que ya existen, igual que la 0005 con los permisos de la fase 2. El Administrador los recibe aunque la empresa
-- sea anterior a esta migración (hallazgo del revisor de la pieza A). El número 0006 está reservado para la auditoría
-- de la pieza C; se acepta el salto.
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales`: el Administrador, los dos; Gerencia, Marketing,
-- Coordinación de marketing y Atención al cliente, `contactos:ver`; y Coordinación de marketing y Atención al cliente,
-- también `contactos:manejar`. Los permisos que el Administrador ya hubiera ajustado en esas empresas no se tocan: solo se
-- agregan estos dos códigos nuevos, que nadie pudo haber quitado todavía.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('contactos:ver', 'Ver los contactos de la empresa, sus datos y su consentimiento'),
    ('contactos:manejar', 'Crear y cambiar contactos y registrar su consentimiento');

-- Como en la 0005, el dueño de las tablas deja de estar sujeto a la seguridad por fila solo dentro de esta migración (con
-- FORCE y sin empresa fijada no vería ninguna fila de `roles` ni podría escribir en `rol_permisos`); al final se vuelve a
-- poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias. Los nombres son los de
-- `ROLES_BASE` en `usuarios-domain`.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN ('contactos:ver', 'contactos:manejar')
WHERE r.es_sistema
  AND r.nombre IN ('Administrador', 'Gerencia', 'Marketing', 'Coordinación de marketing', 'Atención al cliente')
  AND (
      r.nombre = 'Administrador'
      OR p.codigo = 'contactos:ver'
      OR r.nombre IN ('Coordinación de marketing', 'Atención al cliente')
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
