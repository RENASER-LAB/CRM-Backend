#!/usr/bin/env bash
# Antes de cada commit de las specs 012 y 019: lista los archivos COMPARTIDOS que están en el índice (los que exige avisar ANTES
# a la sesión «crm backend», AGENTS.md «Varios agentes en paralelo», regla 1). Sale en 1 si hay alguno, para que el
# aviso se mande antes de hacer el commit. Incidentes: I-001 de la 012 y I-001 de la 019 (kernel avisado tarde).
compartidos=$(git diff --cached --name-only | grep -E '^(platform/|shared/|apps/api/|Cargo\.toml$|deploy/|scripts/|AGENTS\.md$|funcionalidades\.json$|PROGRESO\.md$|architecture-tests/|\.claude/rules/|modules/[^/]+/api/)' | grep -vE '^modules/(ia|publicaciones|archivos|ventas|eventos)/api/')
if [[ -n $compartidos ]]; then
  echo "Archivos compartidos en este commit: avisa ANTES a la sesión «crm backend»:" >&2
  echo "$compartidos" >&2
  exit 1
fi
