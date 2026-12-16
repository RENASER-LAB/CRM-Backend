#!/usr/bin/env bash
# Código del segundo factor (TOTP, RFC 6238: SHA-1, 6 dígitos, 30 s) de las cuentas de PRUEBA del realm de desarrollo
# (plataforma, rosa, juan, ana, beto, luis, mia y sinverificar comparten este secreto, que está en deploy/local/keycloak/crm-realm.json).
# Solo para local: con él se entra desde el navegador sin una app autenticadora. Solo usa la biblioteca estándar.
#
#   scripts/codigo-otp.sh [DESFASE]   imprime el código actual (DESFASE en periodos de 30 s; por defecto 0)
set -euo pipefail
OTP_PRUEBA=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ
python3 -I -c '
import base64, hmac, hashlib, struct, sys, time
h = hmac.new(base64.b32decode(sys.argv[1]), struct.pack(">Q", int(time.time() // 30) + int(sys.argv[2])), hashlib.sha1).digest()
o = h[19] & 15
print("%06d" % ((struct.unpack(">I", h[o:o + 4])[0] & 0x7FFFFFFF) % 1000000))' "$OTP_PRUEBA" "${1:-0}"
