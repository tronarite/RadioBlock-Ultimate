"""Prueba de ciclo_catalogo.aplicar_respuestas con veredictos del juez sobre copias del mismo audio.
Un "No" se extiende a las copias pendientes (propagar_negra), pero cada entrada juzgada conserva su propio
veredicto, se apliquen en el orden que se apliquen. Carpeta de datos temporal.

  python pruebas/prueba_respuestas.py
"""
import os
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path

import numpy as np

TMP = Path(tempfile.mkdtemp(prefix="prueba_respuestas_"))
os.environ["RB_DATA"] = str(TMP)
os.environ.pop("RB_DB", None)
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import ciclo_catalogo  # noqa: E402  (fija RB_DB = <RB_DATA>/catalogo.db)
import catalogo  # noqa: E402
import fingerprint as fp  # noqa: E402
import store  # noqa: E402

FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def huella(semilla: int) -> bytes:
    r = np.random.default_rng(semilla)
    t = np.arange(store.SAMPLE_RATE // 4 + 1) / store.SAMPLE_RATE
    pcm = np.concatenate([0.3 * np.sin(2 * np.pi * r.uniform(200, 3000) * t) for _ in range(80)]).astype(np.float32)
    return fp.fingerprint_to_bytes(fp.fingerprint(pcm, store.SAMPLE_RATE))


def caso(orden: list[tuple[str, str]]) -> dict[str, tuple[str, int]]:
    """Catalogo con A, B y C (el mismo audio) y D (otro); aplica los veredictos en `orden`."""
    for f in ("catalogo.db", "respuestas.db"):
        (TMP / f).unlink(missing_ok=True)
    c = store.conn2()
    catalogo.ensure(c)
    mismo, otro = huella(1), huella(2)
    ids = {}
    for nombre, h in (("A", mismo), ("B", mismo), ("C", mismo), ("D", otro)):
        ids[nombre] = c.execute("INSERT INTO catalog(radio, huella, n_hashes, dur, estado, confirmado) "
                                "VALUES ('x', ?, 0, 20, 'activo', 0)", (h,)).lastrowid
    c.commit()
    r = sqlite3.connect(str(TMP / "respuestas.db"))
    r.execute("CREATE TABLE respuestas (id INTEGER PRIMARY KEY AUTOINCREMENT, catalog_id INTEGER NOT NULL, "
              "resp TEXT NOT NULL, ts TEXT DEFAULT CURRENT_TIMESTAMP, aplicada INTEGER NOT NULL DEFAULT 0, "
              "fuente TEXT NOT NULL DEFAULT 'usuario')")
    r.executemany("INSERT INTO respuestas(catalog_id, resp, fuente) VALUES (?, ?, 'ia')",
                  [(ids[n], v) for n, v in orden])
    r.commit()
    r.close()
    ciclo_catalogo.aplicar_respuestas(c)
    res = {n: tuple(c.execute("SELECT estado, confirmado FROM catalog WHERE id=?", (i,)).fetchone()) for n, i in ids.items()}
    c.close()
    return res


def main() -> None:
    try:
        for orden in ([("A", "no"), ("B", "si")], [("B", "si"), ("A", "no")]):
            print(f"  veredictos en orden {orden}:", flush=True)
            res = caso(orden)
            ok(res["A"] == ("lista_negra", 1), f"A (No) queda en lista negra {res['A']}")
            ok(res["B"] == ("activo", 1), f"B (Si, copia de A) se queda como anuncio {res['B']}")
            ok(res["C"] == ("lista_negra", 1), f"C (copia sin juzgar) hereda el No {res['C']}")
            ok(res["D"] == ("activo", 0), f"D (otro audio) no se toca {res['D']}")
    finally:
        shutil.rmtree(TMP, ignore_errors=True)
    if FALLOS:
        print(f"prueba_respuestas: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_respuestas: correcta", flush=True)


if __name__ == "__main__":
    main()
