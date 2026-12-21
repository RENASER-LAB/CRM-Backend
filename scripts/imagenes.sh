#!/usr/bin/env bash
# Imágenes de Docker de las pruebas locales y del CI, en un solo lugar. Cada una se puede cambiar por variable de entorno:
# el CI las baja del espejo de Google (mirror.gcr.io) para no agotar el límite anónimo de Docker Hub (issue #43).
# Se carga con `source scripts/imagenes.sh` desde los scripts que levantan contenedores de prueba.
# PostgreSQL 18 con la extensión pgvector 0.8.7 (spec 025, aprobada por el dueño el 2026-12-17): la imagen oficial de pgvector.
IMAGEN_PG=${IMAGEN_PG:-pgvector/pgvector:0.8.7-pg18}
IMAGEN_MAILPIT=${IMAGEN_MAILPIT:-axllent/mailpit:v1.35.1}
