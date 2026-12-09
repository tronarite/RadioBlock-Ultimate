"""Transcribe (faster-whisper, CPU) el audio de las entradas del catalogo para poder
clasificarlas por lo que dicen. Guarda en data/transcripciones.db (clave 'e<id>'; las 'h<id>' de bases
antiguas eran huecos, ya retirados).
  python ia_transcribir.py [--todas]     (por defecto solo las pendientes de revisar; --todas = tambien las ya contestadas)
Una entrada se transcribe si no tiene texto o si su wav ha cambiado desde que se transcribio (el afinado lo recorta).
"""
from __future__ import annotations

import argparse
import os
import sqlite3
from pathlib import Path

DATA = Path(os.environ.get("RB_DATA") or Path(__file__).resolve().parent / "data")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--todas", action="store_true")
    ap.add_argument("--hilos", type=int, default=3)
    a = ap.parse_args()
    cat = sqlite3.connect(f"file:{(DATA / 'catalogo.db').as_posix()}?mode=ro", uri=True, timeout=30)
    filtro = "estado IN ('activo','lista_negra')" if a.todas else "estado='activo' AND confirmado=0"
    pend = cat.execute(f"SELECT id FROM catalog WHERE {filtro} AND wav IS NOT NULL ORDER BY n_matches DESC").fetchall()
    cat.close()
    t = sqlite3.connect(str(DATA / "transcripciones.db"), timeout=30)
    t.execute("CREATE TABLE IF NOT EXISTS t (clave TEXT PRIMARY KEY, texto TEXT NOT NULL)")
    cols = {x[1] for x in t.execute("PRAGMA table_info(t)")}
    for col, tipo in (("mtime", "REAL"), ("ts", "TEXT")):   # fecha del wav transcrito y cuando se transcribio (UTC)
        if col not in cols:
            t.execute(f"ALTER TABLE t ADD COLUMN {col} {tipo}")
    hechas = dict(t.execute("SELECT clave, mtime FROM t"))

    def falta(i: int) -> bool:
        f = DATA / "entradas" / f"{i}.wav"
        if not f.exists():
            return False
        if f"e{i}" not in hechas:
            return True
        m = hechas[f"e{i}"]   # None en las transcripciones antiguas: no se rehacen
        return m is not None and abs(f.stat().st_mtime - m) > 1

    faltan = [i for (i,) in pend if falta(i)]
    if not faltan:
        return
    from faster_whisper import WhisperModel
    m = WhisperModel("small", device="cpu", compute_type="int8", cpu_threads=a.hilos)
    for i in faltan:
        f = DATA / "entradas" / f"{i}.wav"
        mtime = f.stat().st_mtime
        try:   # un wav roto no debe dejar sin transcribir a las demas (se reintenta en la vuelta siguiente)
            segs, _ = m.transcribe(str(f), language="es", beam_size=1)
            texto = " ".join(s.text.strip() for s in segs)
        except Exception as e:
            print(f"no se puede transcribir {f.name}: {type(e).__name__}: {e}", flush=True)
            continue
        t.execute("INSERT OR REPLACE INTO t(clave, texto, mtime, ts) VALUES (?,?,?,datetime('now'))",
                  (f"e{i}", texto, mtime))
        t.commit()
        print("transcrita", i, flush=True)


if __name__ == "__main__":
    main()
