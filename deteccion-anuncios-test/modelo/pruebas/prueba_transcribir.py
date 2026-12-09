"""Prueba de ia_transcribir.py con el audio de una entrada roto. No toca data/: usa una carpeta temporal.
Necesita el modelo 'small' de faster-whisper ya descargado (no descarga nada: HF_HUB_OFFLINE=1).

  python pruebas/prueba_transcribir.py

Dos entradas pendientes: la que mas suena tiene el wav roto y la otra uno bueno. El wav roto no debe parar
la transcripcion de las demas (el ciclo la lanza cada 2 h empezando siempre por la misma).
"""
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
import soundfile as sf

MODELO_DIR = Path(__file__).resolve().parent.parent
FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def main() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="prueba_transcribir_"))
    try:
        (tmp / "entradas").mkdir()
        c = sqlite3.connect(str(tmp / "catalogo.db"))
        c.execute("CREATE TABLE catalog (id INTEGER PRIMARY KEY, estado TEXT, confirmado INTEGER, wav TEXT, n_matches INTEGER)")
        c.executemany("INSERT INTO catalog VALUES (?,?,?,?,?)",
                      [(1, "activo", 0, "1.wav", 10), (2, "activo", 0, "2.wav", 5)])
        c.commit()
        c.close()
        (tmp / "entradas" / "1.wav").write_bytes(b"RIFF\x00\x00\x00\x00WAVEfmt roto")
        sr = 22050
        sf.write(str(tmp / "entradas" / "2.wav"), (np.sin(np.arange(2 * sr) * 0.05) * 0.1).astype(np.float32), sr)

        env = dict(os.environ, RB_DATA=str(tmp), HF_HUB_OFFLINE="1")
        r = subprocess.run([sys.executable, str(MODELO_DIR / "ia_transcribir.py"), "--hilos", "2"], env=env,
                           capture_output=True, text=True, timeout=600)
        ok(r.returncode == 0, f"termina sin error (codigo {r.returncode}){'' if r.returncode == 0 else ': ' + r.stderr.strip().splitlines()[-1]}")
        t = sqlite3.connect(str(tmp / "transcripciones.db"))
        claves = {k for (k,) in t.execute("SELECT clave FROM t")}
        t.close()
        ok("e2" in claves, "la entrada buena se transcribe aunque la anterior este rota")
        ok("e1" not in claves, "la rota no se guarda (se reintenta en la vuelta siguiente)")
        ok("1.wav" in r.stdout, "avisa en el log de la entrada rota")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    if FALLOS:
        print(f"prueba_transcribir: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_transcribir: correcta", flush=True)


if __name__ == "__main__":
    main()
