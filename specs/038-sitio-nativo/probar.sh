#!/usr/bin/env bash
# Ejecutar desde pesado.sh. La construcción solo usa los módulos de desarrollo previamente instalados.
set -euo pipefail
cd "$(dirname "$0")/../.."
npm --prefix modules/generador/outbound/kit/web run comprobar
specs/033-revision-local/probar.sh
test -s target/ensayo-038/sondear.json
