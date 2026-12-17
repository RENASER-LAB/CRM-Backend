-- Spec 025 (RAG de documentos para la IA): los permisos `documentos:ver` y `documentos:manejar`. Esta migración los suma al
-- catálogo (`kernel::Permiso` tiene los mismos códigos, con las mismas descripciones, y una prueba de integración los compara)
-- y los da a los roles base de las empresas que ya existen, igual que la 0009. Los números 0017 (fase 5) y 0018 (spec 023)
-- son de otras piezas; se acepta el salto.
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales` (decisión del dueño, 2026-12-17, Q7): el
-- Administrador y Coordinación de marketing, los dos; Gerencia, solo `documentos:ver`; Marketing y Atención al cliente,
-- ninguno. Los permisos que el Administrador ya hubiera ajustado no se tocan: solo se agregan estos dos códigos nuevos.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('documentos:ver', 'Ver los documentos que consulta la IA, su estado y a qué roles se entregan'),
    ('documentos:manejar', 'Subir documentos para la IA, elegir a qué roles se entregan, retirarlos y reintentarlos');

-- Como en la 0009, el dueño de las tablas deja de estar sujeto a la seguridad por fila solo dentro de esta migración y al final
-- se vuelve a poner FORCE. La migración corre en una transacción: si algo falla, nada queda a medias.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN ('documentos:ver', 'documentos:manejar')
WHERE r.es_sistema
  AND (
      r.nombre IN ('Administrador', 'Coordinación de marketing')
      OR (r.nombre = 'Gerencia' AND p.codigo = 'documentos:ver')
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
