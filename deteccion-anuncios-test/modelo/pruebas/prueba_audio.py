"""Prueba de audio.load_range con clips que faltan o estan rotos. No toca data/: usa una carpeta temporal.

  python pruebas/prueba_audio.py

Tres clips seguidos en la base: uno bueno, uno cuyo archivo no existe y uno roto. load_range no debe lanzar
(si lanza, la vuelta del ciclo entera se pierde), el bueno sale tal cual y los otros dos como silencio.
"""
import datetime as dt
import os
import shutil
import sys
import tempfile
from pathlib import Path

import numpy as np

tmp = Path(tempfile.mkdtemp(prefix="prueba_audio_"))
os.environ["RB_DATA"] = str(tmp)
os.environ.pop("RB_DB", None)
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import audio  # noqa: E402
import store  # noqa: E402

FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def main() -> None:
    try:
        ok(store.DATA_DIR == tmp, "la prueba usa la carpeta temporal")
        sr, dur = store.SAMPLE_RATE, store.CLIP_SECONDS
        c = store.conn()
        t0 = dt.datetime(2026, 11, 6, 8, 0, 0).timestamp()
        bueno = (np.sin(np.arange(dur * sr) / 7) * 0.5).astype(np.float32)
        (store.CLIPS_DIR / "x").mkdir(parents=True, exist_ok=True)
        for k, nombre in enumerate(("bueno", "falta", "roto")):
            c.execute("INSERT INTO clips (radio, timestamp, path) VALUES (?,?,?)",
                      ("x", dt.datetime.fromtimestamp(t0 + k * dur).isoformat(timespec="seconds"), f"x/{nombre}.wav"))
        c.commit()
        audio.write_wav(store.CLIPS_DIR / "x" / "bueno.wav", bueno)
        (store.CLIPS_DIR / "x" / "roto.wav").write_bytes(b"RIFF\x00\x00\x00\x00WAVE")

        try:
            pcm = audio.load_range(c, "x", t0, t0 + 3 * dur)
            ok(True, "no lanza con un clip que falta y otro roto")
        except Exception as e:
            ok(False, f"lanza {type(e).__name__}: {e}")
            return
        ok(len(pcm) == 3 * dur * sr, f"largo {len(pcm)} muestras")
        ok(np.allclose(pcm[:dur * sr], bueno, atol=1e-4), "el clip bueno sale tal cual")
        ok(not pcm[dur * sr:].any(), "el que falta y el roto salen como silencio")
        ok(len(audio._ILEGIBLES) == 2, f"avisa una vez por clip ({len(audio._ILEGIBLES)})")
        audio.load_range(c, "x", t0, t0 + 3 * dur)
        ok(len(audio._ILEGIBLES) == 2, "la segunda lectura no repite el aviso")
        c.close()
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    if FALLOS:
        print(f"prueba_audio: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_audio: correcta", flush=True)


if __name__ == "__main__":
    main()
