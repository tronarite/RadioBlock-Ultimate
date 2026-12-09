"""Prueba de segments_repeat.find_segments (lo que se repite en el audio) con 25 min de audio sintetico:
un 'anuncio' de 20 s que suena 3 veces sobre una melodia que no se repite, 2 min de silencio digital y
1 min de clips que faltan. Usa una carpeta de datos temporal. Tarda unos 15 s.

  python pruebas/prueba_repeticion.py
"""
import datetime as dt
import os
import shutil
import sys
import tempfile
from pathlib import Path

import numpy as np

TMP = Path(tempfile.mkdtemp(prefix="prueba_repeticion_"))
os.environ["RB_DATA"] = str(TMP)
os.environ.pop("RB_DB", None)
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import soundfile as sf  # noqa: E402
import segments_repeat  # noqa: E402
import store  # noqa: E402

SR = store.SAMPLE_RATE
FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def melodia(segundos: float, semilla: int) -> np.ndarray:
    """Notas de 0,25 s a frecuencias al azar: con otra semilla, otro audio que no coincide."""
    r = np.random.default_rng(semilla)
    t = np.arange(SR // 4 + 1) / SR
    notas = [0.3 * np.sin(2 * np.pi * r.uniform(200, 3000) * t) + 0.2 * np.sin(2 * np.pi * r.uniform(200, 3000) * t)
             for _ in range(int(segundos * 4) + 1)]
    return np.concatenate(notas)[:int(segundos * SR)].astype(np.float32)


def main() -> None:
    try:
        dur, pos = 1500, [200, 700, 1100]
        x = melodia(dur, 1)
        anuncio = melodia(20, 99)
        for p in pos:
            x[p * SR:(p + 20) * SR] = anuncio
        x[400 * SR:520 * SR] = 0                       # silencio digital
        hueco = range(850, 910)                         # clips que no se grabaron
        c = store.conn2()
        t0 = dt.datetime(2026, 12, 1, 10, 0, 0).timestamp()
        (store.CLIPS_DIR / "x").mkdir(parents=True, exist_ok=True)
        for k in range(0, dur, store.CLIP_SECONDS):
            if k in hueco:
                continue
            f = f"x/{k:05d}.wav"
            sf.write(str(store.CLIPS_DIR / f), x[k * SR:(k + store.CLIP_SECONDS) * SR], SR)
            c.execute("INSERT INTO clips(radio, timestamp, path) VALUES (?,?,?)",
                      ("x", dt.datetime.fromtimestamp(t0 + k).isoformat(timespec="seconds"), f))
        c.commit()

        segments_repeat.find_segments(c, "x")
        tramos = [(a - t0, b - t0, g) for a, b, g in
                  c.execute("SELECT t_start, t_end, group_key FROM segments WHERE source='repeat' ORDER BY t_start")]
        for a, b, _g in tramos:
            print(f"    tramo {a:7.1f} - {b:7.1f} s", flush=True)
        ok(len(tramos) == 3, f"salen 3 tramos repetidos ({len(tramos)})")
        ok(len({g for *_x, g in tramos}) == 1, "los 3 en el mismo grupo")
        cubre = all(any(a <= p + 1 and b >= p + 19 for a, b, _g in tramos) for p in pos)
        ok(cubre, "cada emision del anuncio queda cubierta")
        ok(all(b - a <= 20 + segments_repeat.PAD_START_S + segments_repeat.PAD_END_S + 2 for a, b, _g in tramos),
           "ningun tramo se come el programa de alrededor")
        ok(not any(a < 520 and b > 400 for a, b, _g in tramos), "el silencio no se toma por repeticion")
        ok(segments_repeat.find_segments(c, "x") == 0, "una segunda pasada no duplica tramos")

        c.execute("DELETE FROM clips")
        c.commit()
        ok(segments_repeat.find_segments(c, "x") == 0, "sin audio no falla (0 tramos)")
        c.close()
    finally:
        shutil.rmtree(TMP, ignore_errors=True)
    if FALLOS:
        print(f"prueba_repeticion: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_repeticion: correcta", flush=True)


if __name__ == "__main__":
    main()
