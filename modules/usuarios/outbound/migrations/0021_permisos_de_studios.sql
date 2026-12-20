-- Spec 041 (Studios): los permisos `studios:ver`, `studios:pedir` y `studios:aprobar`. Esta migración los suma al catálogo
-- (`kernel::Permiso` tiene los mismos códigos, con las mismas descripciones, y una prueba de integración los compara) y los da a
-- los roles base de las empresas que ya existen, igual que la 0017. El Administrador los recibe aunque la empresa sea anterior.
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales` (spec 041, «Decisiones por confirmar» 3): el
-- Administrador, los tres; Coordinación de marketing, los tres; Marketing, `studios:ver` y `studios:pedir`; Gerencia,
-- `studios:ver` y `studios:aprobar`; Atención al cliente, ninguno. Solo se agregan estos tres códigos nuevos, que nadie pudo
-- haber quitado todavía.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('studios:ver', 'Ver las producciones de video, sus materiales y el perfil de marca'),
    ('studios:pedir', 'Pedir producciones de video y registrar material'),
    ('studios:aprobar', 'Aprobar o devolver los videos listos para revisión');

-- Como en la 0017, el dueño de las tablas deja de estar sujeto a la seguridad por fila solo dentro de esta migración; al final
-- se vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN ('studios:ver', 'studios:pedir', 'studios:aprobar')
WHERE r.es_sistema
  AND (
      r.nombre IN ('Administrador', 'Coordinación de marketing')
      OR (r.nombre = 'Marketing' AND p.codigo IN ('studios:ver', 'studios:pedir'))
      OR (r.nombre = 'Gerencia' AND p.codigo IN ('studios:ver', 'studios:aprobar'))
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
