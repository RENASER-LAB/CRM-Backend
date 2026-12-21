-- Spec 024 (campañas, landings y leads de anuncios, plan §12): los permisos `campanas:ver`, `campanas:manejar`,
-- `campanas:publicar`, `landings:generar`, `anuncios:ver` y `anuncios:manejar`. Esta migración los suma al catálogo
-- (`kernel::Permiso` tiene los mismos códigos, con las mismas descripciones, y una prueba de integración los compara) y los da a
-- los roles base de las empresas que ya existen, igual que la 0017. El número es el siguiente libre de `main` al abrir la T0
-- (reservado: 0020).
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales`: el Administrador, los seis; Gerencia, `campanas:ver`
-- y `anuncios:ver`; Marketing, `campanas:ver`; Coordinación de marketing, todos salvo `anuncios:manejar`; Atención al cliente,
-- ninguno. Solo se agregan estos seis códigos nuevos, que nadie pudo haber quitado todavía.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('campanas:ver', 'Ver las campañas, sus landings, pasos y revisiones'),
    ('campanas:manejar', 'Crear y editar campañas, landings, cuestionarios y pasos; subir y aprobar páginas'),
    ('campanas:publicar', 'Publicar y terminar campañas'),
    ('landings:generar', 'Pedir, cambiar y cancelar landings con IA (gasta el cupo del plan)'),
    ('anuncios:ver', 'Ver las cuentas que anuncian, los Pixeles y su estado'),
    ('anuncios:manejar', 'Registrar y cambiar cuentas que anuncian y Pixeles');

-- Como en la 0017: sin FORCE solo dentro de esta transacción, para ver los roles de todas las empresas.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN (
    'campanas:ver', 'campanas:manejar', 'campanas:publicar', 'landings:generar', 'anuncios:ver', 'anuncios:manejar'
)
WHERE r.es_sistema
  AND r.nombre IN ('Administrador', 'Gerencia', 'Marketing', 'Coordinación de marketing')
  AND (
      r.nombre = 'Administrador'
      OR (r.nombre = 'Coordinación de marketing' AND p.codigo <> 'anuncios:manejar')
      OR (r.nombre = 'Gerencia' AND p.codigo IN ('campanas:ver', 'anuncios:ver'))
      OR (r.nombre = 'Marketing' AND p.codigo = 'campanas:ver')
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
