-- Spec 018 (fase 4, seguimiento): los permisos `seguimiento:ver`, `seguimiento:manejar` y `seguimiento:ver_todo`. Esta migración
-- los suma al catálogo (`kernel::Permiso` tiene los mismos códigos, con las mismas descripciones, y una prueba de integración los
-- compara) y los da a los roles base de las empresas que ya existen, igual que la 0005 y la 0007. El Administrador los recibe
-- aunque la empresa sea anterior a esta migración. Los números 0006 (auditoría), 0007 (contactos) y 0008 (chats) son de otras
-- piezas; se acepta el salto.
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales` (decisión del dueño, 2026-12-15): el Administrador,
-- Gerencia y Coordinación de marketing, los tres; Marketing y Atención al cliente, `seguimiento:ver` y `seguimiento:manejar`.
-- Los permisos que el Administrador ya hubiera ajustado en esas empresas no se tocan: solo se agregan estos tres códigos nuevos,
-- que nadie pudo haber quitado todavía.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('seguimiento:ver', 'Ver el seguimiento de las personas interesadas: bandeja, kanban, tareas e indicadores'),
    ('seguimiento:manejar', 'Crear oportunidades, moverlas de etapa, cambiar su asesor, marcar tareas y registrar interacciones'),
    ('seguimiento:ver_todo', 'Ver el seguimiento de toda la empresa, no solo lo propio');

-- Como en la 0005, el dueño de las tablas deja de estar sujeto a la seguridad por fila solo dentro de esta migración (con FORCE y
-- sin empresa fijada no vería ninguna fila de `roles` ni podría escribir en `rol_permisos`); al final se vuelve a poner FORCE. La
-- migración corre en una transacción: si algo falla, nada queda a medias. Los nombres son los de `ROLES_BASE` en `usuarios-domain`.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN ('seguimiento:ver', 'seguimiento:manejar', 'seguimiento:ver_todo')
WHERE r.es_sistema
  AND r.nombre IN ('Administrador', 'Gerencia', 'Marketing', 'Coordinación de marketing', 'Atención al cliente')
  AND (
      p.codigo IN ('seguimiento:ver', 'seguimiento:manejar')
      OR r.nombre IN ('Administrador', 'Gerencia', 'Coordinación de marketing')
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
