"""python -m radioblock [emisora o URL ...]      (sin nada: ser)"""
from __future__ import annotations

import argparse
import json
import re
from pathlib import Path
from urllib.parse import urlparse

from .clasificador import Clasificador
from .oido import Oido
from .servidor import Emisora, servir

LISTA = json.loads(Path(__file__).with_name("emisoras.json").read_text(encoding="utf-8"))


def main() -> None:
    a = argparse.ArgumentParser(prog="radioblock", description="La radio, con musica suave en vez de anuncios.")
    a.add_argument("emisoras", nargs="*", default=["ser"], help=f"{', '.join(LISTA)} o la URL de cualquier otra")
    a.add_argument("--host", default="127.0.0.1", help="0.0.0.0 para oirla desde otros aparatos")
    a.add_argument("--puerto", type=int, default=8070)
    a.add_argument("--datos", type=Path, default=Path("datos"), help="donde se guarda lo aprendido")
    a.add_argument("--modelo", default="small", help="modelo de voz: base (ligero), small, medium (preciso)")
    a.add_argument("--dispositivo", default="auto", choices=["auto", "cpu", "cuda"])
    a = a.parse_args()
    elegidas = {}
    for e in a.emisoras:
        if e in LISTA:
            elegidas[e] = LISTA[e]
        elif "://" in e or Path(e).exists():
            u = urlparse(e)
            clave = re.sub(r"\W+", "-", (u.netloc + u.path) if "://" in e else Path(e).stem).strip("-").lower()
            elegidas[clave] = {"nombre": u.netloc or Path(e).stem, "url": e}
        else:
            raise SystemExit(f"No conozco '{e}'. Conocidas: {', '.join(LISTA)}. Tambien vale una URL.")
    a.datos.mkdir(parents=True, exist_ok=True)
    print("Cargando modelos (la primera vez se descargan)...", flush=True)
    oido, clas = Oido(a.modelo, dispositivo=a.dispositivo), Clasificador()
    print(f"Modelo de voz {a.modelo} en {oido.dispositivo}", flush=True)
    try:
        servir(a.host, a.puerto, {k: Emisora(k, e["nombre"], e["url"], oido, clas, a.datos) for k, e in elegidas.items()})
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
