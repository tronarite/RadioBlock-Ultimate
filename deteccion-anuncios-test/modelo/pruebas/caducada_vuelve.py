"""Diagnostico (no es una prueba que pase): una campana caducada que vuelve a sonar no se da de alta otra vez.

La guia (docs/GUIA_IA.md, tabla de clases) dice que una entrada `caducado` "no existe para nadie", pero
catalogo.construir la cuenta entre las existentes: si el audio repetido coincide con ella (_misma), lo cuenta
como "ya estaba" y no crea nada. Como el indice de escaneo solo carga activo y lista_negra, esa cuna no se
vuelve a detectar ni a silenciar. Pendiente de decision del usuario (ver NOCHE.md, vuelta 19).

Monta 25 min de audio sintetico con un anuncio de 20 s que suena 3 veces y ejecuta segments_repeat +
construir dos veces: sin catalogo previo y con la misma cuna ya caducada. Carpeta de datos temporal.

  python pruebas/caducada_vuelve.py
"""
import datetime as dt
import os
import shutil
import sys
import tempfile
from pathlib import Path

import numpy as np

TMP = Path(tempfile.mkdtemp(prefix="caducada_vuelve_"))
os.environ["RB_DATA"] = str(TMP)
os.environ.pop("RB_DB", None)
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import ciclo_catalogo  # noqa: E402,F401  (fija RB_DB = <RB_DATA>/catalogo.db)
import catalogo  # noqa: E402
import segments_repeat  # noqa: E402
import soundfile as sf  # noqa: E402
import store  # noqa: E402

SR = store.SAMPLE_RATE


def melodia(segundos: float, semilla: int) -> np.ndarray:
    r = np.random.default_rng(semilla)
    t = np.arange(SR // 4 + 1) / SR
    notas = [0.3 * np.sin(2 * np.pi * r.uniform(200, 3000) * t) + 0.2 * np.sin(2 * np.pi * r.uniform(200, 3000) * t)
             for _ in range(int(segundos * 4) + 1)]
    return np.concatenate(notas)[:int(segundos * SR)].astype(np.float32)


def vuelta(con_caducada: bool) -> None:
    for f in TMP.iterdir():
        shutil.rmtree(f) if f.is_dir() else f.unlink()
    x = melodia(1500, 1)
    anuncio = melodia(20, 99)
    for p in (200, 700, 1100):
        x[p * SR:(p + 20) * SR] = anuncio
    c = store.conn2()
    catalogo.ensure(c)
    t0 = dt.datetime(2026, 12, 1, 10).timestamp()
    (store.CLIPS_DIR / "x").mkdir(parents=True, exist_ok=True)
    for k in range(0, 1500, store.CLIP_SECONDS):
        f = f"x/{k:05d}.wav"
        sf.write(str(store.CLIPS_DIR / f), x[k * SR:(k + store.CLIP_SECONDS) * SR], SR)
        c.execute("INSERT INTO clips(radio, timestamp, path) VALUES (?,?,?)",
                  ("x", dt.datetime.fromtimestamp(t0 + k).isoformat(timespec="seconds"), f))
    c.commit()
    if con_caducada:   # la misma cuna, dada de alta hace meses (un anuncio confirmado) y caducada por no sonar
        a, b = t0 + 197.6, t0 + 221.2
        h = catalogo._huella_rango(c, "x", a, b)
        c.execute("INSERT INTO catalog(radio, huella, n_hashes, dur, estado, confirmado, t_origen, last_seen) "
                  "VALUES ('x', ?, ?, ?, 'caducado', 1, ?, ?)",
                  (catalogo.fp.fingerprint_to_bytes(h), len(h), b - a, t0 - 90 * 86400, t0 - 60 * 86400))
        c.commit()
    segments_repeat.find_segments(c, "x")
    st = catalogo.construir(c, "x")
    vivas = c.execute("SELECT COUNT(*) FROM catalog WHERE estado IN ('activo', 'lista_negra')").fetchone()[0]
    c.close()
    print(f"==> {'con' if con_caducada else 'sin'} la cuna ya caducada: {st}; entradas que se escanean: {vivas}",
          flush=True)


if __name__ == "__main__":
    try:
        vuelta(False)
        vuelta(True)
    finally:
        shutil.rmtree(TMP, ignore_errors=True)
