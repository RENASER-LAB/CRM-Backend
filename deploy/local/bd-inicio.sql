-- Usuario de la aplicación: NO es superusuario, porque un superusuario se salta la seguridad por fila.
CREATE ROLE crm_app LOGIN PASSWORD 'solo-desarrollo' NOSUPERUSER NOBYPASSRLS;
CREATE DATABASE crm OWNER crm_app;
