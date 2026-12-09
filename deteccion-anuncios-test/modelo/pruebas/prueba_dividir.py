"""Prueba de catalogo.escanear + afinar/dividir con audio sintetico: un bloque de dos cunas (A 15 s, pausa
de 0,4 s, B 15 s) que suena entero 3 veces y por separado 2+2 se divide en la pausa en A y B. Si siempre
suena entero, no se divide (solo se recorta). Carpeta de datos temporal. Tarda unos 25 s.

  python pruebas/prueba_dividir.py
"""
import datetime as dt
import os
import shutil
import sys
import tempfile
from pathlib import Path

import numpy as np

TMP = Path(tempfile.mkdtemp(prefix="prueba_dividir_"))
os.environ["RB_DATA"] = str(TMP)
os.environ.pop("RB_DB", None)
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import ciclo_catalogo  # noqa: E402,F401  (fija RB_DB = <RB_DATA>/catalogo.db)
import catalogo  # noqa: E402
import fingerprint as fp  # noqa: E402
import soundfile as sf  # noqa: E402
import store  # noqa: E402

SR = store.SAMPLE_RATE
DUR = 1500
FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def melodia(segundos: float, semilla: int) -> np.ndarray:
    r = np.random.default_rng(semilla)
    t = np.arange(SR // 4 + 1) / SR
    notas = [0.3 * np.sin(2 * np.pi * r.uniform(200, 3000) * t) + 0.2 * np.sin(2 * np.pi * r.uniform(200, 3000) * t)
             for _ in range(int(segundos * 4) + 1)]
    return np.concatenate(notas)[:int(segundos * SR)].astype(np.float32)


def montar(juntos: list[int], solo_a: list[int], solo_b: list[int]):
    """Audio con el bloque y las cunas sueltas en esos segundos; la entrada es el bloque de la primera vez."""
    for f in TMP.iterdir():
        shutil.rmtree(f) if f.is_dir() else f.unlink()
    a_, b_ = melodia(15, 11), melodia(15, 22)
    bloque = np.concatenate([a_, np.zeros(int(0.4 * SR), np.float32), b_])
    x = melodia(DUR, 1)
    for p in juntos:
        x[p * SR:p * SR + len(bloque)] = bloque
    for p in solo_a:
        x[p * SR:p * SR + len(a_)] = a_
    for p in solo_b:
        x[p * SR:p * SR + len(b_)] = b_
    c = store.conn2()
    catalogo.ensure(c)
    t0 = dt.datetime(2026, 12, 1, 10).timestamp()
    (store.CLIPS_DIR / "x").mkdir(parents=True, exist_ok=True)
    for k in range(0, DUR, store.CLIP_SECONDS):
        f = f"x/{k:05d}.wav"
        sf.write(str(store.CLIPS_DIR / f), x[k * SR:(k + store.CLIP_SECONDS) * SR], SR)
        c.execute("INSERT INTO clips(radio, timestamp, path) VALUES (?,?,?)",
                  ("x", dt.datetime.fromtimestamp(t0 + k).isoformat(timespec="seconds"), f))
    a, b = t0 + juntos[0] - 1, t0 + juntos[0] + len(bloque) / SR + 1     # con margen, como sale de construir
    h = catalogo._huella_rango(c, "x", a, b)
    eid = c.execute("INSERT INTO catalog(radio, huella, n_hashes, dur, estado, confirmado, t_origen) "
                    "VALUES ('x', ?, ?, ?, 'activo', 0, ?)", (fp.fingerprint_to_bytes(h), len(h), b - a, a)).lastrowid
    c.commit()
    dets = catalogo.escanear(c, "x", t0, t0 + DUR, catalogo.Indice.desde_bd(c, "x"))
    catalogo.guardar_detecciones(c, "x", dets)
    return c, t0, eid, len(dets)


def main() -> None:
    try:
        print("  bloque A+B 3 veces, A sola 2 veces y B sola 2 veces:", flush=True)
        c, t0, eid, n = montar([100, 400, 700], [1000, 1250], [1100, 1350])
        ok(n == 7, f"el escaneo encuentra las 7 emisiones ({n})")
        ok(catalogo.afinar(c, "x", eid), "afinar cambia la entrada")
        filas = c.execute("SELECT id, estado, dur, t_origen FROM catalog ORDER BY t_origen").fetchall()
        vivas = [(r["dur"], r["t_origen"] - t0) for r in filas if r["estado"] == "activo"]
        ok(c.execute("SELECT estado FROM catalog WHERE id=?", (eid,)).fetchone()[0] == "caducado",
           "el bloque se da de baja")
        ok(len(vivas) == 2, f"y en su lugar quedan 2 cunas ({[(round(d, 1), round(t, 1)) for d, t in vivas]})")
        if len(vivas) == 2:
            (da, ta), (db, tb) = vivas
            ok(abs(ta + da - 115.2) < 1.5 and abs(tb - 115.2) < 1.5, "cortadas en la pausa (115,0-115,4 s)")
            ok(14 <= da <= 17.5 and 14 <= db <= 17.5, "cada una de unos 15 s (con su margen)")
        c.close()

        print("  bloque A+B que siempre suena entero (5 veces):", flush=True)
        c, t0, eid, n = montar([100, 400, 700, 1000, 1300], [], [])
        catalogo.afinar(c, "x", eid)
        fila = c.execute("SELECT estado, dur FROM catalog WHERE id=?", (eid,)).fetchone()
        ok(fila["estado"] == "activo" and c.execute("SELECT COUNT(*) FROM catalog").fetchone()[0] == 1,
           f"no se divide (sigue una sola entrada de {fila['dur']:.1f} s)")
        c.close()
    finally:
        shutil.rmtree(TMP, ignore_errors=True)
    if FALLOS:
        print(f"prueba_dividir: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_dividir: correcta", flush=True)


if __name__ == "__main__":
    main()
