-- Spec 003: al iniciar sesión hay que saber a qué empresas pertenece la persona, antes de saber la empresa del
-- pedido. En vez de abrir la seguridad por fila, se suma una política de SOLO LECTURA: con app.usuario_id fijado, la
-- persona ve sus propias membresías y los roles de las empresas donde las tiene. Las políticas se suman (OR) a la de
-- por_empresa, que sigue igual. Sin app.usuario_id, esta política no deja ver nada.
CREATE POLICY propias ON usuarios.membresias FOR SELECT
    USING (usuario_id = NULLIF(current_setting('app.usuario_id', true), '')::uuid);

CREATE POLICY de_mis_empresas ON usuarios.roles FOR SELECT
    USING (empresa_id IN (
        SELECT m.empresa_id FROM usuarios.membresias m
        WHERE m.usuario_id = NULLIF(current_setting('app.usuario_id', true), '')::uuid
    ));
