"""Pasa una grabacion por el motor de verdad, sin esperar al tiempo real, y dice que silencia.

    python -m radioblock.probar audio.mp3 [--memoria m.db] [--salida sale.mp3] [--texto]
"""
from __future__ import annotations

import argparse
import subprocess
import time

from .clasificador import PESOS, Clasificador
from .memoria import Memoria
from .motor import PASO_S, SR, Motor
from .oido import Oido


def main() -> None:
    a = argparse.ArgumentParser()
    a.add_argument("audio")
    a.add_argument("--memoria", default=":memory:")
    a.add_argument("--salida", help="guarda aqui el audio limpio")
    a.add_argument("--texto", action="store_true", help="ensena que oye y que nota le da")
    a.add_argument("--pesos", default=PESOS)
    a.add_argument("--modelo", default="small")
    a.add_argument("--dispositivo", default="auto")
    a = a.parse_args()
    lee = subprocess.Popen(["ffmpeg", "-v", "error", "-i", a.audio, "-ac", "2", "-ar", str(SR), "-f", "s16le", "-"],
                           stdout=subprocess.PIPE)
    graba = a.salida and subprocess.Popen(["ffmpeg", "-v", "error", "-y", "-f", "s16le", "-ac", "2", "-ar", str(SR),
                                           "-i", "-", "-b:a", "128k", a.salida], stdin=subprocess.PIPE)
    mem = Memoria(a.memoria)
    m = Motor(Oido(a.modelo, dispositivo=a.dispositivo), Clasificador(pesos=a.pesos), mem)
    m.hora = lambda: t0 + m.n / SR
    t0, cpu, palabras, notas = time.time(), time.process_time(), {}, {}
    sobra = m.retraso * 4
    while True:
        x = lee.stdout.read(SR * 4)
        m.entra(x)
        while m.analizar():
            palabras.update({p[0]: p for p in m.pal})
            notas.update(m.texto)
        y = m.sacar(todo=not x)
        if graba:
            graba.stdin.write(y[sobra:])                 # sin el minuto de espera del principio
            sobra = max(0, sobra - len(y))
        if not x:
            break
    if graba:
        graba.stdin.close()
        graba.wait()
    if m.mudo:                                           # la grabacion acaba en mitad de un bloque
        m.bloques.append((m.desde, m.n / SR))
    mmss = lambda t: f"{int(t // 60):02d}:{int(t % 60):02d}"
    if a.texto:
        for k in range(0, max(notas, default=0) + 1, 3):
            c = k * PASO_S
            dentro = any(i <= c <= f for i, f in m.bloques)
            print(mmss(c), "#" if dentro else " ", f"{notas.get(k, 0):+.1f}",
                  "".join(p[2] for t, p in sorted(palabras.items()) if c - 7.5 <= (p[0] + p[1]) / 2 < c + 7.5).strip())
    print("silenciado:", " ".join(f"{mmss(i)}-{mmss(f)}" for i, f in m.bloques) or "nada")
    print(f"{m.n / SR:.0f} s de audio en {time.time() - t0:.0f} s (CPU {time.process_time() - cpu:.0f} s); "
          f"{len(mem)} trozos en memoria")


if __name__ == "__main__":
    main()
