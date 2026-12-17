-- Spec 023 (aprobar y publicar): los permisos `publicaciones:aprobar`, `publicaciones:programar` y `publicaciones:reglas`. Esta
-- migración los suma al catálogo (`kernel::Permiso` tiene los mismos códigos, con las mismas descripciones, y una prueba de
-- integración los compara) y los da a los roles base de las empresas que ya existen, igual que la 0007 y la 0009. Los números
-- 0011 a 0014 y 0017 son de otras piezas (la 0017, de la fase 5); se acepta el salto.
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales` (decisión del dueño, 2026-12-17, P4-A): el Administrador
-- y Coordinación de marketing, los tres; Gerencia y Marketing, solo `publicaciones:programar`; Atención al cliente, ninguno. Los
-- permisos que el Administrador ya hubiera ajustado no se tocan: solo se agregan estos tres códigos nuevos.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('publicaciones:aprobar', 'Aprobar o devolver las publicaciones que esperan a Coordinación'),
    ('publicaciones:programar', 'Elegir dónde y cuándo sale una publicación, cancelar y reintentar sus salidas'),
    ('publicaciones:reglas', 'Decidir qué formatos pasan siempre por Coordinación');

-- Como en la 0009, el dueño de las tablas deja de estar sujeto a la seguridad por fila solo dentro de esta migración y al final se
-- vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN ('publicaciones:aprobar', 'publicaciones:programar', 'publicaciones:reglas')
WHERE r.es_sistema
  AND r.nombre IN ('Administrador', 'Gerencia', 'Marketing', 'Coordinación de marketing')
  AND (
      p.codigo = 'publicaciones:programar'
      OR r.nombre IN ('Administrador', 'Coordinación de marketing')
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
