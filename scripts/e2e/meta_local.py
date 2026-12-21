"""Simulador efímero para las comprobaciones de Meta. Solo escucha en la máquina."""
import hmac
import json
import os
import re
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlsplit

TOKEN = "Bearer " + os.environ["CRM_META_TOKEN_LOCAL"]
INFORME = {"eventos": [], "lecturas": 0, "listas": 0, "formularios": 0}


class Meta(BaseHTTPRequestHandler):
    def log_message(self, *_):
        """Omite cabeceras y rutas, incluso ante errores."""

    def responder(self, datos, estado=200):
        """Entrega una respuesta JSON cerrada en cada petición."""
        cuerpo = json.dumps(datos).encode()
        self.send_response(estado)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(cuerpo)))
        self.end_headers()
        self.wfile.write(cuerpo)

    def autorizado(self):
        """Exige la credencial temporal de este ensayo."""
        if hmac.compare_digest(self.headers.get("Authorization", ""), TOKEN):
            return True
        self.responder({}, 403)
        return False

    def do_GET(self):
        """Simula el formulario, la lista y la última hora completa del Pixel."""
        ruta = urlsplit(self.path)
        if ruta.path == "/_pruebas":
            return self.responder(INFORME)
        if not self.autorizado():
            return
        if re.fullmatch(r"/act_[0-9]+/adspixels", ruta.path):
            INFORME["listas"] += 1
            return self.responder({"data": [{"id": "123451234", "name": "Pixel E2E"}]})
        if re.fullmatch(r"/[0-9]+/stats", ruta.path):
            fin = parse_qs(ruta.query).get("end_time", [""])[0]
            if not fin.isdecimal():
                return self.responder({}, 400)
            INFORME["lecturas"] += 1
            return self.responder({"data": [{
                "aggregation": "event", "start_time": (int(fin) // 3600 - 1) * 3600,
                "data": [{"event": "Etapa_Taller_Entro", "count": 3},
                         {"event": "Lead", "count": 2}, {"event": "PageView", "count": 5}]
            }]})
        if re.fullmatch(r"/[0-9]+", ruta.path):
            INFORME["formularios"] += 1
            return self.responder({"id": ruta.path[1:], "form_id": "21", "campaign_id": "951753",
                                   "field_data": [{"name": "full_name", "values": ["Ana Ensayo"]},
                                                  {"name": "phone_number", "values": ["+51987001234"]}]})
        self.responder({}, 404)

    def do_POST(self):
        """Cuenta cada entrega real sin conservar datos del visitante ni filtrar duplicados."""
        if not self.autorizado():
            return
        destino = re.fullmatch(r"/([0-9]+)/events", self.path)
        try:
            longitud = int(self.headers["Content-Length"])
            if not destino or not 0 < longitud <= 65536:
                raise ValueError
            evento, = json.loads(self.rfile.read(longitud))["data"]
            usuario = evento["user_data"]
            for campo in ("ph", "em") if "em" in usuario else ("ph",):
                valor, = usuario[campo]
                if not re.fullmatch("[0-9a-f]{64}", valor):
                    raise ValueError
            if evento["action_source"] != "website" or evento["event_time"] <= 0:
                raise ValueError
            INFORME["eventos"].append({"id": evento["event_id"], "nombre": evento["event_name"],
                                       "pixel": destino[1]})
        except (KeyError, ValueError, TypeError):
            return self.responder({}, 400)
        self.responder({"events_received": 1})


if __name__ == "__main__":
    with HTTPServer(("127.0.0.1", 0), Meta) as servidor:
        print(servidor.server_port, flush=True)
        servidor.serve_forever()
