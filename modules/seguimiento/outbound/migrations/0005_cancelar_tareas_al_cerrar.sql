-- Spec 018, decisión del dueño del 2026-12-16: al cerrar una oportunidad (cliente o perdido) sus tareas pendientes se cancelan, y si la
-- reabren se arma la cadencia de nuevo desde ese día.
--
-- `tareas.cancelada_en`: una tarea cancelada ya no está pendiente (no sale en «hoy» ni se puede marcar) y se queda en la tabla como
-- historial; una tarea no puede estar hecha y cancelada a la vez.
-- `ciclo` (en la oportunidad y en cada tarea): la cadencia que corre hoy. Reabrir sube el ciclo y trae sus cuatro tareas nuevas; la ficha
-- y los intentos solo miran el ciclo actual, y un paso no se repite dentro de un ciclo.
ALTER TABLE seguimiento.tareas ADD COLUMN cancelada_en timestamptz;
ALTER TABLE seguimiento.tareas ADD COLUMN ciclo smallint NOT NULL DEFAULT 1 CHECK (ciclo >= 1);
ALTER TABLE seguimiento.tareas
    ADD CONSTRAINT tareas_cancelada_o_hecha CHECK (cancelada_en IS NULL OR hecha_en IS NULL);
ALTER TABLE seguimiento.oportunidades ADD COLUMN ciclo smallint NOT NULL DEFAULT 1 CHECK (ciclo >= 1);

DROP INDEX seguimiento.tareas_un_paso_por_oportunidad;
CREATE UNIQUE INDEX tareas_un_paso_por_ciclo
    ON seguimiento.tareas (empresa_id, oportunidad_id, ciclo, paso_cadencia) WHERE paso_cadencia IS NOT NULL;

DROP INDEX seguimiento.tareas_pendientes;
CREATE INDEX tareas_pendientes ON seguimiento.tareas (empresa_id, vence_en) WHERE hecha_en IS NULL AND cancelada_en IS NULL;
