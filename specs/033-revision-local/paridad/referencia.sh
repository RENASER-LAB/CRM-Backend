#!/bin/bash
# Compila el ejemplo de 024 en una copia desechable, conservando la salida intacta para el control negativo.
set -euo pipefail
guia=$(realpath "$(dirname "$0")")
origen=$(realpath "${1:?Indica la copia local verificada de landing-service con dependencias instaladas}")
mkdir -p target/b4
destino=$(mktemp -d "$PWD/target/b4/referencia.XXXXXXXX")
cp -a --reflink=auto "$origen"/{marca,contratos,sitio} "$destino/"
cd "$destino"
sha256sum --check "$guia/origen.sha256"
cd sitio
export ASTRO_TELEMETRY_DISABLED=1 npm_config_offline=true RN_CRM_URL=''
# El modo de ensayo siempre deshabilita el envío a terceros, incluso si hay configuración de entorno.
compilar() {
    npm run exportar -- ejemplo --pixel stub --registro-url '' --crm-url '' --salida "$destino/$1"
}
compilar intacto
# Decisiones del 18/12/2026. Solo queda la entrada General y desaparece la comparación con VIP.
node --input-type=module <<'JS'
import fs from 'node:fs';
import assert from 'node:assert/strict';
const evento = 'src/eventos/ejemplo/evento.json';
const datos = JSON.parse(fs.readFileSync(evento, 'utf8'));
assert.deepEqual(datos.planes.map(p => [p.id, p.precio]), [['general', 80], ['vip', 150]]);
datos.planes.pop();
fs.writeFileSync(evento, JSON.stringify(datos));
const portada = 'src/eventos/ejemplo/landing/Landing.astro';
const html = fs.readFileSync(portada, 'utf8');
const faq = html.match(/ *<details>\s*<summary>¿Qué cambia entre la entrada General y la VIP\?<\/summary>\s*<p>[^<]*<\/p>\s*<\/details>/g);
assert.equal(faq.length, 1);
fs.writeFileSync(portada, html.replace(faq[0], ''));
const registro = 'src/kit/registro/Registro.astro';
const formulario = fs.readFileSync(registro,'utf8');
const condicion = 'i === pasos.length - 1 && cuestionario.consentimiento_datos';
assert.equal(formulario.split(condicion).length, 2);
fs.writeFileSync(registro, formulario.replace(condicion, 'i === 0 && cuestionario.consentimiento_datos'));
JS
compilar aprobado
# Datos artificiales para las piezas opcionales, fuera del ejemplo y sin solicitar servicios.
cp "$guia"/{complementos,gracias-base}.astro src/pages/
ffmpeg -nostdin -loglevel error -f lavfi -i color=c=black:s=160x90:d=10 -c:v libx264 -pix_fmt yuv420p src/eventos/ejemplo/medios/ensayo.mp4
compilar opcionales
printf '%s\n' "$destino"
