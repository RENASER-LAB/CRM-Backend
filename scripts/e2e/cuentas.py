"""Cuenta las cuentas de Keycloak con un correo (E2E de invitaciones): `cuentas.py URL_REALM contar CORREO` imprime el número.
Solo biblioteca estándar. Usa la cuenta de arranque de prueba (realm master): nunca apunta a producción."""
import json, sys, urllib.parse, urllib.request

REALM, ACCION, CORREO = sys.argv[1:4]
ORIGEN = "{0.scheme}://{0.netloc}".format(urllib.parse.urlparse(REALM))
datos = urllib.parse.urlencode({"grant_type": "password", "client_id": "admin-cli", "username": "admin", "password": "solo-desarrollo"}).encode()
token = json.load(urllib.request.urlopen(f"{ORIGEN}/realms/master/protocol/openid-connect/token", datos))["access_token"]
if ACCION != "contar":
    sys.exit(f"acción desconocida: {ACCION}")
pedido = urllib.request.Request(f"{ORIGEN}/admin/realms/crm/users?exact=true&email=" + urllib.parse.quote(CORREO),
                                headers={"authorization": "Bearer " + token})
print(len(json.load(urllib.request.urlopen(pedido))))
