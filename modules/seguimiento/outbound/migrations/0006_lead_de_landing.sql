-- Spec 027 (registro desde la landing). Cuatro datos más en `leads`, que docs/bd/modelo.txt recoge: `calificado` y `puntaje` (lo que
-- calculó el servidor con el cuestionario), `marca_id` (para qué marca se registró la persona: así un registro repetido encuentra la
-- oportunidad que alimentó, aunque haya sido una que ya estaba abierta) y `completado_en` (cuándo terminó el formulario: NULA = lead
-- incompleto, el de quien dejó sus datos y no terminó; el mismo `id_externo` lo completa después). Sin sus datos, `calificado`,
-- `puntaje` y `marca_id` son nulos en los leads anteriores. `completado_en` lleva `DEFAULT now()` a propósito: todo lead que se
-- inserte sin decirlo (los de «crear oportunidad», los de Meta, los ya existentes al migrar) nace completo; solo el registro de una
-- landing escribe NULL a propósito. `marca_id` nace con su clave foránea compuesta a `empresas.marcas (empresa_id, id)`, como las de
-- conversaciones, ia y publicaciones (las claves entre esquemas sí se usan; `empresas` se migra antes): la base rechaza una marca
-- que no existe o que es de otra empresa. La columna es nueva y nace vacía, así que no hay filas que revisar. Las demás claves que
-- faltan (por ejemplo `oportunidades.marca_id`) son del issue #51.
ALTER TABLE seguimiento.leads
    ADD COLUMN calificado    boolean,
    ADD COLUMN puntaje       integer,
    ADD COLUMN marca_id      uuid,
    ADD COLUMN completado_en timestamptz DEFAULT now(),
    ADD CONSTRAINT leads_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id);

-- Los leads solo se agregan y se leen, salvo completar uno incompleto: para eso, y nada más, `crm_app` puede cambiar `completado_en`,
-- `calificado` y `puntaje` de `leads` y la `respuesta` de `lead_respuestas` (una pregunta que ya estaba vale la última). El resto
-- (contacto, marca, id externo, datos originales, fecha de recibido…) no se puede cambiar, y nada se borra. La seguridad por fila
-- sigue igual.
GRANT UPDATE (completado_en, calificado, puntaje) ON seguimiento.leads TO crm_app;
GRANT UPDATE (respuesta) ON seguimiento.lead_respuestas TO crm_app;

-- Los leads que ya existían nacieron completos: su hora es la de cuando llegaron, no la de esta migración. Con FORCE y sin empresa
-- fijada el dueño no vería ninguna fila y el UPDATE no haría nada: se quita solo aquí, dentro de la transacción, y se vuelve a poner.
ALTER TABLE seguimiento.leads NO FORCE ROW LEVEL SECURITY;
UPDATE seguimiento.leads SET completado_en = recibido_en;
ALTER TABLE seguimiento.leads FORCE ROW LEVEL SECURITY;

-- Un lead completo ya no se cambia ni se reabre: solo se puede tocar uno incompleto, y solo para completarlo. Así la base asegura
-- que «quedó completo» pase una sola vez (de eso dependen la inscripción y el aviso a Meta). Se suma a la política por empresa.
CREATE POLICY solo_completar ON seguimiento.leads AS RESTRICTIVE FOR UPDATE
    USING (completado_en IS NULL)
    WITH CHECK (completado_en IS NOT NULL);
