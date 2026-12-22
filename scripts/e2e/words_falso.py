"""Transcriptor de mentira para Studios (spec 041): escribe siempre las mismas cuatro palabras. Lo usan scripts/e2e.sh y scripts/demo.sh
en lugar de Whisper, con sus mismos argumentos: el audio de entrada y el archivo de salida."""
import json
import sys

PALABRAS = [("Hola", 0.0, 0.4), ("bienvenidos", 0.5, 1.1), ("a", 1.2, 1.3), ("Renaser", 1.4, 2.0)]
with open(sys.argv[2], "w", encoding="utf-8") as salida:
    json.dump([{"text": t, "start": a, "end": b} for t, a, b in PALABRAS], salida)
