-- Dos usuarios, ninguno superusuario (un superusuario se salta la seguridad por fila):
-- crm_migraciones es dueño de las tablas y corre las migraciones; crm_app es el de la app y solo lee, crea y actualiza.
CREATE ROLE crm_migraciones LOGIN PASSWORD 'solo-desarrollo' NOSUPERUSER NOBYPASSRLS;
CREATE ROLE crm_app LOGIN PASSWORD 'solo-desarrollo' NOSUPERUSER NOBYPASSRLS;
CREATE DATABASE crm OWNER crm_migraciones;
-- La extensión de vectores (spec 025) no es «trusted»: solo la crea un superusuario. La migración ia 0006 la exige y no la
-- crea; aquí la crea `postgres` en la base del CRM.
\connect crm
CREATE EXTENSION IF NOT EXISTS vector;
