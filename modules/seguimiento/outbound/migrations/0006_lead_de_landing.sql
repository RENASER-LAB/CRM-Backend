-- Spec 027 (registro desde la landing). Tres datos más en `leads`, que docs/bd/modelo.txt todavía no trae (queda anotado como pregunta
-- en la spec): `calificado` y `puntaje` (lo que calculó el servidor con el cuestionario) y `marca_id` (para qué marca se registró la
-- persona: así un registro repetido encuentra la oportunidad que alimentó, aunque haya sido una que ya estaba abierta). Todos nulos en
-- los leads anteriores. Solo se agregan columnas: los permisos no cambian (los leads solo se agregan y se leen) y la seguridad por fila
-- sigue igual. Sin clave foránea en `marca_id`, como en `oportunidades`: las marcas son de otro módulo.
ALTER TABLE seguimiento.leads
    ADD COLUMN calificado boolean,
    ADD COLUMN puntaje    integer,
    ADD COLUMN marca_id   uuid;
