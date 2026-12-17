#!/usr/bin/env bash
# Imágenes de Docker de las pruebas locales y del CI, en un solo lugar. Cada una se puede cambiar por variable de entorno:
# el CI las baja del espejo de Google (mirror.gcr.io) para no agotar el límite anónimo de Docker Hub (issue #43).
# Se carga con `source scripts/imagenes.sh` desde los scripts que levantan contenedores de prueba.
IMAGEN_PG=${IMAGEN_PG:-postgres:18}
IMAGEN_MAILPIT=${IMAGEN_MAILPIT:-axllent/mailpit:v1.35.1}
