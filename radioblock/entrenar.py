"""Calcula pesos.npz (lo que distingue el habla de un anuncio). Solo hace falta si se quiere reentrenar.

    python -m radioblock.entrenar CARPETA [--sin PREFIJO ...]

CARPETA (privada, no va al repositorio) contiene:
    txt/<nombre>.json   [[inicio, fin, palabra], ...] en segundos
    verdad.txt          <nombre> <inicio del audio> A|P mmss-mmss ...   (A anuncio, P autopromocion: no se usa)
    ejemplos.txt        A|N <texto>                                     (frases sueltas; N = programa)
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import numpy as np

from . import clasificador as K
from .motor import PASO_S, VENTANA_S

ESCALA, C, TEMPLE = 4.0, 3.0, 0.4      # medidos dejando fuera cada vez la hora que se examina


def verdad(carpeta: Path) -> dict[str, tuple[float, list[tuple[str, float, float]]]]:
    sale = {}
    for linea in (carpeta / "verdad.txt").read_text(encoding="utf-8").splitlines():
        p = linea.split()
        if not p:
            continue
        t0, s = float(p[1]), lambda z: int(z[:-2]) * 60 + int(z[-2:])
        zonas = sale.setdefault(p[0], (t0, []))[1]
        zonas += [(k, *(t0 + s(z) for z in r.split("-"))) for k, r in zip(p[2::2], p[3::2])]
    return sale


def ventanas(carpeta: Path, nombre: str, zonas) -> tuple[list[str], list[int]]:
    pal = json.loads((carpeta / "txt" / f"{nombre}.json").read_text(encoding="utf-8"))
    medio = np.array([(a + b) / 2 for a, b, _ in pal])
    textos, y = [], []
    for c in np.arange(pal[0][0], pal[-1][1], PASO_S):
        t = K.limpiar("".join(pal[i][2] for i in np.nonzero(abs(medio - c) <= VENTANA_S / 2)[0]))
        cubre = {q: sum(max(0, min(c + 10, b) - max(c - 10, a)) for k, a, b in zonas if k == q) / 20 for q in "AP"}
        clase = 1 if cubre["A"] >= .6 else 0 if cubre["A"] + cubre["P"] < .05 else -1
        if clase >= 0 and len(t.split()) >= K.MIN_PALABRAS:
            textos.append(t)
            y.append(clase)
    return textos, y


def main() -> None:
    from sklearn.linear_model import LogisticRegression

    a = argparse.ArgumentParser()
    a.add_argument("carpeta", type=Path)
    a.add_argument("--sin", nargs="*", default=[], help="nombres que se dejan fuera, para examinar con ellos")
    a.add_argument("--salida", type=Path, default=K.PESOS)
    a = a.parse_args()
    clas, X, Y = K.Clasificador(hilos=6), [], []
    (a.carpeta / "vectores").mkdir(exist_ok=True)
    for nombre, (_t0, zonas) in verdad(a.carpeta).items():
        if any(nombre.startswith(s) for s in a.sin):
            continue
        textos, y = ventanas(a.carpeta, nombre, zonas)
        cache = a.carpeta / "vectores" / f"{nombre}.npy"
        if not cache.exists() or len(np.load(cache, mmap_mode="r")) != len(textos):
            np.save(cache, clas.vectores(textos))
        X.append(np.load(cache))
        Y += y
    ejemplos = a.carpeta / "ejemplos.txt"
    if ejemplos.exists():
        filas = [x.split(" ", 1) for x in ejemplos.read_text(encoding="utf-8").splitlines() if x.strip()]
        X.append(clas.vectores([t for _, t in filas]))
        Y += [int(k == "A") for k, _ in filas]
    X, Y = np.concatenate(X), np.array(Y)
    m = LogisticRegression(C=C, class_weight="balanced", max_iter=3000).fit(X * ESCALA, Y)
    np.savez(a.salida, w=(m.coef_[0] * ESCALA * TEMPLE).astype(np.float32), b=np.float32(m.intercept_[0] * TEMPLE))
    print(f"{len(Y)} ventanas ({Y.sum()} de anuncio) -> {a.salida}")


if __name__ == "__main__":
    main()
