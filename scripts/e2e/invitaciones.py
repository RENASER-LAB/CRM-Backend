"""E2E de las invitaciones con contraseña (spec 013, 013-R7 y R8), contra Keycloak 26.8.2 y Mailpit reales.

Uso (lo llama scripts/e2e/invitaciones.sh; solo biblioteca estándar):
    python3 -I scripts/e2e/invitaciones.py URL_REALM URL_MAILPIT_DE_KEYCLOAK CORREO_INVITADO ARCHIVO_DEL_TOKEN

Lo que hace, con el backend ya habiendo invitado a CORREO_INVITADO con acceso «contrasena»:
  1. la cuenta de servicio `crm-invitaciones` (client_credentials) solo puede manejar usuarios del realm: lee usuarios y NO
     puede leer ni crear clientes, ni ver roles, ni cambiar el realm, ni tocar el realm master, ni entrar con contraseña;
  2. la cuenta que el backend creó está habilitada, SIN contraseña y con el correo sin verificar, y el correo de Keycloak le pide
     poner el segundo factor y la contraseña (las acciones viajan en el enlace, no se guardan en la cuenta);
  3. recorre como un navegador el enlace del correo de Keycloak: configura el OTP, pone la contraseña y queda con el correo
     verificado y con credenciales de verdad;
  4. entra con ella (password grant del cliente de pruebas, con el OTP) y deja su token de acceso en ARCHIVO_DEL_TOKEN, para que
     el E2E acepte la invitación con una sesión real.
Imprime una línea «✔» o «✘» por comprobación y sale con el número de fallas.
"""
import base64, hashlib, hmac, html, http.cookiejar, json, re, secrets, struct, sys, time
import urllib.error, urllib.parse, urllib.request
from html.parser import HTMLParser

REALM, BUZON, CORREO, ARCHIVO_TOKEN = sys.argv[1:5]
ORIGEN = "{0.scheme}://{0.netloc}".format(urllib.parse.urlparse(REALM))
CLAVE_NUEVA = "Nueva-" + secrets.token_hex(6)
SECRETO_DE_SERVICIO = "solo-desarrollo-crm-invitaciones"  # el del realm de prueba; en producción llega por variable de entorno
fallas = 0


def comprobar(descripcion, condicion, detalle=""):
    """Imprime el resultado de una comprobación y cuenta las que fallan."""
    global fallas
    if condicion:
        print(f"  ✔ {descripcion}")
    else:
        fallas += 1
        print(f"  ✘ {descripcion} {detalle}"[:300])


def totp(secreto_b32, desfase=0):
    """Código TOTP (RFC 6238: HMAC-SHA1, 6 dígitos, 30 s) de un secreto en base32; `desfase` en ventanas de 30 s."""
    clave = base64.b32decode(secreto_b32.replace(" ", "").upper())
    h = hmac.new(clave, struct.pack(">Q", int(time.time() // 30) + desfase), hashlib.sha1).digest()
    o = h[19] & 15
    return "%06d" % ((struct.unpack(">I", h[o:o + 4])[0] & 0x7FFFFFFF) % 1000000)


class _SinRedireccion(urllib.request.HTTPRedirectHandler):
    """Deja ver cada redirección en vez de seguirla sola."""
    def redirect_request(self, *args, **kwargs):
        return None


class _Formularios(HTMLParser):
    """Junta los formularios de una página: id, acción y campos con su valor."""
    def __init__(self):
        super().__init__()
        self.formularios, self._actual = [], None

    def handle_starttag(self, etiqueta, atributos):
        a = dict(atributos)
        if etiqueta == "form":
            self._actual = {"id": a.get("id", ""), "accion": html.unescape(a.get("action", "")), "campos": {}}
            self.formularios.append(self._actual)
        elif etiqueta == "input" and self._actual is not None and a.get("name"):
            if a.get("type") not in ("checkbox", "radio", "submit", "button") or a.get("checked") is not None:
                self._actual["campos"][a["name"]] = a.get("value", "")

    def handle_endtag(self, etiqueta):
        if etiqueta == "form":
            self._actual = None


class Navegador:
    """Un navegador mínimo, sin JavaScript, con su propia sesión de cookies (el mismo de scripts/e2e-ingreso.py)."""
    def __init__(self):
        jar = http.cookiejar.CookieJar(http.cookiejar.DefaultCookiePolicy(secure_protocols=("https", "wss", "http")))
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar), _SinRedireccion)
        self.pagina, self.url, self.codigo = "", "", 0

    def pedir(self, url, datos=None):
        """GET (o POST con `datos`) y sigue las redirecciones dentro de Keycloak."""
        for _ in range(12):
            cuerpo = urllib.parse.urlencode(datos).encode() if datos is not None else None
            try:
                r = self.opener.open(urllib.request.Request(url, data=cuerpo), timeout=30)
                self.codigo, self.pagina, self.url = r.status, r.read().decode("utf-8", "replace"), url
                return self.pagina
            except urllib.error.HTTPError as e:
                destino = e.headers.get("Location")
                if e.code in (301, 302, 303, 307) and destino:
                    url, datos = urllib.parse.urljoin(url, destino), None
                    if not url.startswith(ORIGEN):
                        self.codigo, self.pagina, self.url = e.code, "", url
                        return ""
                    continue
                self.codigo, self.pagina, self.url = e.code, e.read().decode("utf-8", "replace"), url
                return self.pagina
        raise RuntimeError("demasiadas redirecciones")

    def formulario(self, id_):
        """Acción y campos del formulario `id_` de la página actual (None si no está)."""
        p = _Formularios(); p.feed(self.pagina)
        return next((f for f in p.formularios if f["id"] == id_), None)

    def enviar(self, id_, **campos):
        """Envía el formulario `id_` con sus campos ocultos y los `campos` dados."""
        f = self.formulario(id_)
        if f is None:
            raise RuntimeError(f"no hay formulario «{id_}» en la página ({self.url[:80]})")
        return self.pedir(urllib.parse.urljoin(self.url, f["accion"]), {**f["campos"], **campos})


def llamar(metodo, url, token, cuerpo=None):
    """Una llamada JSON con un token de portador; devuelve (estado, json o None)."""
    pedido = urllib.request.Request(url, method=metodo, data=json.dumps(cuerpo).encode() if cuerpo is not None else None,
                                    headers={"authorization": "Bearer " + token, "content-type": "application/json"})
    try:
        r = urllib.request.urlopen(pedido); datos = r.read()
        return r.status, (json.loads(datos) if datos else None)
    except urllib.error.HTTPError as e:
        return e.code, None


def token_de(cliente, secreto, realm="crm"):
    """El token del flujo client_credentials de un cliente confidencial."""
    datos = urllib.parse.urlencode({"grant_type": "client_credentials", "client_id": cliente, "client_secret": secreto}).encode()
    return json.load(urllib.request.urlopen(f"{ORIGEN}/realms/{realm}/protocol/openid-connect/token", datos))["access_token"]


def token_de_administracion():
    """El token de la cuenta de arranque de prueba (realm master), para mirar lo que la cuenta de servicio no puede ver."""
    datos = urllib.parse.urlencode({"grant_type": "password", "client_id": "admin-cli", "username": "admin", "password": "solo-desarrollo"}).encode()
    return json.load(urllib.request.urlopen(f"{ORIGEN}/realms/master/protocol/openid-connect/token", datos))["access_token"]


def correo_de_keycloak(destino):
    """Espera en el Mailpit de Keycloak el correo para `destino` y devuelve su mensaje completo."""
    for _ in range(60):
        lista = json.load(urllib.request.urlopen(f"{BUZON}/api/v1/search?query=" + urllib.parse.quote(f"to:{destino}")))
        if lista["messages_count"] >= 1:
            return json.load(urllib.request.urlopen(f"{BUZON}/api/v1/message/{lista['messages'][0]['ID']}"))
        time.sleep(0.5)
    return None


ADM = f"{ORIGEN}/admin/realms/crm"
print("La cuenta de servicio solo maneja usuarios del realm (013-R8)")
servicio = token_de("crm-invitaciones", SECRETO_DE_SERVICIO)
estado, usuarios = llamar("GET", ADM + "/users?exact=true&email=" + urllib.parse.quote(CORREO), servicio)
comprobar("la cuenta de servicio lee y encuentra la cuenta que creó el backend", estado == 200 and len(usuarios) == 1, f"(estado {estado})")
usuario = usuarios[0] if estado == 200 and usuarios else {}
for descripcion, metodo, ruta, cuerpo in [
    ("NO lee los clientes del realm", "GET", "/clients", None),
    ("NO crea un cliente", "POST", "/clients", {"clientId": "intruso", "publicClient": True}),
    ("NO lee los roles del realm", "GET", "/roles", None),
    ("NO lee los proveedores de identidad", "GET", "/identity-provider/instances", None),
    ("NO lee los flujos de autenticación", "GET", "/authentication/flows", None),
    ("NO cambia el realm", "PUT", "", {"realm": "crm", "registrationAllowed": True}),
    ("NO borra el realm", "DELETE", "", None),
    ("NO lee la configuración de eventos", "GET", "/events/config", None),
]:
    e, _ = llamar(metodo, ADM + ruta, servicio, cuerpo)
    comprobar(f"{descripcion} (403)", e == 403, f"(estado {e})")
e, _ = llamar("GET", f"{ORIGEN}/admin/realms/master/users", servicio)
comprobar("NO toca el realm master (el token es del realm «crm»: 401 o 403)", e in (401, 403), f"(estado {e})")
datos = urllib.parse.urlencode({"grant_type": "password", "client_id": "crm-invitaciones", "client_secret": SECRETO_DE_SERVICIO,
                                "username": "rosa", "password": "solo-pruebas"}).encode()
try:
    urllib.request.urlopen(f"{REALM}/protocol/openid-connect/token", datos); entro = True
except urllib.error.HTTPError as e:
    entro = False
comprobar("la cuenta de servicio no sirve para entrar con contraseña (sin password grant)", not entro)
admin_master = token_de_administracion()
_, sa = llamar("GET", ADM + "/users?exact=true&username=service-account-crm-invitaciones", admin_master)
_, mapeo = llamar("GET", f"{ADM}/users/{sa[0]['id']}/role-mappings", admin_master)
roles_de_cliente = {c: [r["name"] for r in v["mappings"]] for c, v in (mapeo.get("clientMappings") or {}).items()}
comprobar("sus únicos roles de cliente son «manage-users» de realm-management", roles_de_cliente == {"realm-management": ["manage-users"]}, str(roles_de_cliente))

print("La cuenta que creó el backend (013-R8)")
comprobar("está habilitada y con el correo SIN verificar", usuario.get("enabled") is True and usuario.get("emailVerified") is False, str(usuario)[:200])
_, credenciales = llamar("GET", f"{ADM}/users/{usuario['id']}/credentials", admin_master)
comprobar("y no tiene ninguna credencial todavía", credenciales == [], str(credenciales))
mensaje = correo_de_keycloak(CORREO)
comprobar("Keycloak le mandó el correo para completar su cuenta", mensaje is not None and "action-token" in mensaje["Text"])
comprobar("el correo le pide poner su contraseña y configurar el segundo factor",
          mensaje is not None and "Actualiza la contraseña" in mensaje["Text"] and "Configurar OTP" in mensaje["Text"], mensaje["Text"][:200] if mensaje else "")
enlace = html.unescape(re.search(r"https?://\S+", mensaje["Text"]).group(0))

print("Completa su cuenta con el enlace del correo (013-R8)")
n = Navegador(); n.pedir(enlace)
# Keycloak muestra primero una página con el enlace «para empezar»; al seguirlo, pide las acciones del correo.
siguiente = [html.unescape(h) for h in re.findall(r'href="([^"]*action-token[^"]*)"', n.pagina)]
if siguiente:
    n.pedir(urllib.parse.urljoin(n.url, siguiente[0]))
secreto = None
for _ in range(6):  # el orden de las acciones lo decide Keycloak: se responde a lo que pida cada página
    if n.formulario("kc-totp-settings-form") is not None:
        manual = re.search(r'<a href="([^"]+)" id="mode-manual"', n.pagina)
        n.pedir(urllib.parse.urljoin(n.url, html.unescape(manual.group(1))))
        secreto = re.search(r'id="kc-totp-secret-key">([^<]+)<', n.pagina).group(1).replace(" ", "")
        n.enviar("kc-totp-settings-form", totp=totp(secreto), userLabel="E2E invitación")
    elif n.formulario("kc-passwd-update-form") is not None:
        n.enviar("kc-passwd-update-form", **{"password-new": CLAVE_NUEVA, "password-confirm": CLAVE_NUEVA})
    elif n.formulario("kc-recovery-codes-settings-form") is not None:
        n.enviar("kc-recovery-codes-settings-form")
    elif n.formulario("kc-update-profile-form") is not None or n.formulario("kc-verify-profile-form") is not None:
        raise SystemExit("  ✘ Keycloak pidió completar el perfil: la cuenta debió nacer con nombre y apellido")
    else:
        break
comprobar("configuró el segundo factor", secreto is not None)
_, usuario = llamar("GET", f"{ADM}/users/{usuario['id']}", admin_master)
comprobar("ya no le quedan acciones pendientes", usuario.get("requiredActions") == [], str(usuario.get("requiredActions")))
comprobar("su correo quedó VERIFICADO (lo demostró al abrir el enlace de su correo)", usuario.get("emailVerified") is True)
_, credenciales = llamar("GET", f"{ADM}/users/{usuario['id']}/credentials", admin_master)
comprobar("tiene contraseña y OTP", {"password", "otp"} <= {c["type"] for c in credenciales}, str([c["type"] for c in credenciales]))

print("Entra con su cuenta y deja su sesión real para aceptar (013-R7)")
datos = urllib.parse.urlencode({"grant_type": "password", "client_id": "crm-pruebas", "username": CORREO, "password": CLAVE_NUEVA,
                                "totp": totp(secreto, +1)}).encode()  # la ventana siguiente: la actual ya se usó al configurar
try:
    sesion = json.load(urllib.request.urlopen(f"{REALM}/protocol/openid-connect/token", datos))
except urllib.error.HTTPError as e:
    sesion = {"error": e.read().decode()[:120]}
comprobar("con su contraseña nueva y su OTP obtiene un token", "access_token" in sesion, str(sesion)[:200])
if "access_token" in sesion:
    with open(ARCHIVO_TOKEN, "w") as f:
        f.write(sesion["access_token"])
sys.exit(fallas)
