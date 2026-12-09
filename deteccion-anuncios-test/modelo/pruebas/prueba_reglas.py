"""Prueba de reglas.py con detecciones al azar (semilla fija): lo que tiene que cumplirse siempre.

  python pruebas/prueba_reglas.py [--casos 5000]

Para cada caso (hasta 12 detecciones A, P o N, algunas de duracion cero o negativa, solapadas y desordenadas):
  1. los tramos mudos salen ordenados, sin solapes, sin tramos vacios y sin dos tramos pegados sin unir;
  2. todo tramo A sale mudo;
  3. el resultado no depende del orden de las detecciones;
  4. una P solo se silencia dentro de [primer anuncio, ultimo anuncio] (entre dos anuncios, reglas 2 y 3);
  5. limitar() no deja ningun tramo de mas de MAX_MUDO_S.
"""
import argparse
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import reglas  # noqa: E402
from reglas import limitar, planificar, restar, unir  # noqa: E402


def largo(x) -> float:
    return sum(b - a for a, b in x)


def comprobar(casos: int, planificar=planificar) -> dict:
    """Devuelve {propiedad: primer caso que la incumple}."""
    rnd = random.Random(1)
    fallos: dict = {}
    redondo = lambda x: [(round(a, 6), round(b, 6)) for a, b in x]
    for _ in range(casos):
        dets = []
        for _ in range(rnd.randint(0, 12)):
            a = round(rnd.uniform(0, 300), 1)
            d = round(rnd.uniform(0, 3) if rnd.random() < 0.3 else rnd.uniform(3, 40), 1)
            dets.append((a, a + (-d if rnd.random() < 0.05 else d), rnd.choice("AAPN")))
        m = planificar(dets)
        A = unir((a, b) for a, b, c in dets if c == "A")
        P = unir((a, b) for a, b, c in dets if c == "P")
        if any(b <= a for a, b in m) or any(m[i][1] > m[i + 1][0] for i in range(len(m) - 1)):
            fallos.setdefault("1. ordenados y sin solapes", (dets, m))
        if any(m[i][1] == m[i + 1][0] for i in range(len(m) - 1)):
            fallos.setdefault("1. sin tramos pegados sin unir", (dets, m))
        if largo(restar(A, m)) > 1e-6:
            fallos.setdefault("2. todo anuncio sale mudo", (dets, m))
        otro = dets[:]
        rnd.shuffle(otro)
        if redondo(planificar(otro)) != redondo(m):
            fallos.setdefault("3. no depende del orden", (dets, m))
        if A:
            fuera = restar(P, [[A[0][0], A[-1][1]]])
            if largo(fuera) - largo(restar(fuera, m)) > 1e-6:
                fallos.setdefault("4. P solo entre anuncios", (dets, m))
        if any(b - a > reglas.MAX_MUDO_S + 1e-9 for a, b in limitar(m)):
            fallos.setdefault("5. limitar", (dets, m))
    return fallos


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--casos", type=int, default=5000)
    a = ap.parse_args()
    fallos = comprobar(a.casos)
    for k, (dets, m) in fallos.items():
        print(f"  [FALLO] {k}\n    detecciones: {sorted(dets)}\n    mudo: {m}", flush=True)
    # la prueba tiene que poder fallar: con un planificar roto a proposito (pierde el ultimo tramo) salta la 2
    roto = comprobar(300, lambda d: planificar(d)[:-1])
    print(f"  [{'ok' if '2. todo anuncio sale mudo' in roto else 'FALLO'}] la prueba detecta una regla rota", flush=True)
    if fallos or "2. todo anuncio sale mudo" not in roto:
        print(f"prueba_reglas: {len(fallos)} propiedades incumplidas en {a.casos} casos", flush=True)
        sys.exit(1)
    print(f"prueba_reglas: correcta ({a.casos} casos al azar)", flush=True)


if __name__ == "__main__":
    main()
