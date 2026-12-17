-- Spec 020 (fase 5, ventas y eventos): los permisos `productos:manejar`, `eventos:manejar`, `eventos:ver`, `inscripciones:manejar`,
-- `pagos:validar`, `checkin:registrar`, `reembolsos:registrar` y `reembolsos:aprobar`. Esta migración los suma al catálogo
-- (`kernel::Permiso` tiene los mismos códigos, con las mismas descripciones, y una prueba de integración los compara) y los da a
-- los roles base de las empresas que ya existen, igual que la 0005, la 0007 y la 0009. El Administrador los recibe aunque la
-- empresa sea anterior a esta migración.
--
-- Permisos iniciales, los mismos de `usuarios_domain::permisos_iniciales` (decisión del dueño, plan §5 de la spec 020): el
-- Administrador, los ocho; Gerencia, `productos:manejar`, `eventos:manejar`, `eventos:ver` y `reembolsos:aprobar`; Atención al
-- cliente, `eventos:ver`, `inscripciones:manejar`, `pagos:validar`, `checkin:registrar` y `reembolsos:registrar`; Marketing y
-- Coordinación de marketing, solo `eventos:ver`. Los permisos que el Administrador ya hubiera ajustado en esas empresas no se
-- tocan: solo se agregan estos ocho códigos nuevos, que nadie pudo haber quitado todavía.

INSERT INTO usuarios.permisos (codigo, descripcion) VALUES
    ('productos:manejar', 'Crear y cambiar los productos y sus precios'),
    ('eventos:manejar', 'Crear y cambiar los eventos, sus fechas, sus cupos y sus recordatorios'),
    ('eventos:ver', 'Ver los eventos, sus inscritos y su lista de espera'),
    ('inscripciones:manejar', 'Inscribir personas a un evento, cambiar o anular su inscripción y manejar la lista de espera'),
    ('pagos:validar', 'Registrar pagos con captura y aprobarlos o rechazarlos'),
    ('checkin:registrar', 'Registrar la asistencia de los inscritos en un evento y deshacerla'),
    ('reembolsos:registrar', 'Pedir un reembolso de un pago'),
    ('reembolsos:aprobar', 'Aprobar o rechazar los reembolsos pedidos');

-- Como en la 0005, el dueño de las tablas deja de estar sujeto a la seguridad por fila solo dentro de esta migración (con FORCE y
-- sin empresa fijada no vería ninguna fila de `roles` ni podría escribir en `rol_permisos`); al final se vuelve a poner FORCE. La
-- migración corre en una transacción: si algo falla, nada queda a medias. Los nombres son los de `ROLES_BASE` en `usuarios-domain`.
ALTER TABLE usuarios.roles NO FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos NO FORCE ROW LEVEL SECURITY;

INSERT INTO usuarios.rol_permisos (empresa_id, rol_id, permiso_codigo)
SELECT r.empresa_id, r.id, p.codigo
FROM usuarios.roles r
JOIN usuarios.permisos p ON p.codigo IN (
    'productos:manejar', 'eventos:manejar', 'eventos:ver', 'inscripciones:manejar',
    'pagos:validar', 'checkin:registrar', 'reembolsos:registrar', 'reembolsos:aprobar'
)
WHERE r.es_sistema
  AND r.nombre IN ('Administrador', 'Gerencia', 'Marketing', 'Coordinación de marketing', 'Atención al cliente')
  AND (
      p.codigo = 'eventos:ver'
      OR r.nombre = 'Administrador'
      OR (r.nombre = 'Gerencia' AND p.codigo IN ('productos:manejar', 'eventos:manejar', 'reembolsos:aprobar'))
      OR (r.nombre = 'Atención al cliente'
          AND p.codigo IN ('inscripciones:manejar', 'pagos:validar', 'checkin:registrar', 'reembolsos:registrar'))
  )
ON CONFLICT DO NOTHING;

ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
ALTER TABLE usuarios.rol_permisos FORCE ROW LEVEL SECURITY;
