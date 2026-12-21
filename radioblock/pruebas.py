"""Pruebas del motor con audio sintetico, en segundos y sin modelos:  python -m unittest radioblock.pruebas"""
import unittest

import numpy as np

from .memoria import Memoria
from .motor import SR, Motor, decidir, musica

SINT = musica()


def sonido(segundos: float, semilla: int) -> np.ndarray:
    """Tonos al azar que cambian cada 0,1 s: con picos claros, como la voz o la musica."""
    r, n = np.random.default_rng(semilla), int(segundos * 10)
    t = np.arange(SR // 10) / SR
    x = np.concatenate([sum(np.sin(2 * np.pi * f * t + p) for f, p in zip(r.uniform(200, 4500, 5), r.uniform(0, 6, 5)))
                        for _ in range(n)])
    return np.repeat((x * 1500).astype(np.int16)[:, None], 2, 1)


class Guion:
    """Hace de oido y de clasificador: `anuncios` son los tramos (s) que el texto delata."""

    def __init__(self, anuncios):
        self.anuncios, self.motor = anuncios, None

    def palabras(self, _pcm):
        t0 = self.motor.ana / SR
        return [(d, d + .5, f" {t0 + d}") for d in range(0, 20)]

    def evidencia(self, textos):
        sale = []
        for t in textos:
            c = np.mean([float(x) for x in t.split()]) if t else 0
            sale.append(3.0 if any(a <= c < b for a, b in self.anuncios) else -1.5)
        return np.array(sale)


def pasar(audio, anuncios, mem):
    g = Guion(anuncios)
    m = g.motor = Motor(g, g, mem, musica_=SINT, hora=lambda: 1e9)
    sale = []
    for i in range(0, len(audio), SR):
        m.entra(audio[i:i + SR].tobytes())
        while m.analizar():
            pass
        sale.append(m.sacar())
    sale.append(m.sacar(todo=True))
    return m, np.frombuffer(b"".join(sale), np.int16).reshape(-1, 2)[m.retraso:]


class Pruebas(unittest.TestCase):
    def test_decidir_ignora_un_despiste(self):
        e = np.array([-2, -2, 3, -2, -2, 3, 3, -1, 3, 3, -2, -2, -2.])
        self.assertEqual("".join("01"[int(x)] for x in decidir(e, False)), "0000011111000")

    def test_silencia_aprende_y_reconoce(self):
        anuncio = sonido(60, 1)
        audio = np.concatenate([sonido(100, 2), anuncio, sonido(200, 3), anuncio, sonido(100, 4)])
        mem = Memoria(":memory:")
        m, sale = pasar(audio, [(100, 160)], mem)        # la segunda vez el texto no lo delata
        self.assertEqual(len(m.bloques), 2, m.bloques)
        for (a, b), (x, y) in zip(m.bloques, [(100, 160), (360, 420)]):
            self.assertLess(abs(a - x) + abs(b - y), 10, m.bloques)
        igual = lambda a, b: np.array_equal(sale[a * SR:b * SR], audio[a * SR:b * SR])
        self.assertTrue(igual(5, 90) and igual(170, 350) and igual(430, 500), "el programa sale intacto")
        self.assertFalse(igual(110, 150))
        self.assertGreater(np.abs(sale[110 * SR:150 * SR]).mean(), 50, "suena musica, no silencio")

    def test_olvida_lo_que_no_era_anuncio(self):
        sintonia = sonido(30, 5)
        mem = Memoria(":memory:")
        pasar(np.concatenate([sonido(60, 6), sintonia, sonido(150, 7)]), [(60, 90)], mem)
        self.assertGreater(len(mem), 0)
        for i in range(4):
            pasar(np.concatenate([sonido(60, 10 + i), sintonia, sonido(150, 20 + i)]), [], mem)
        self.assertLessEqual(len(mem), 1)                # puede quedar un trozo del borde, que no se repite

    def test_fusible(self):
        m, _ = pasar(sonido(900, 8), [(0, 900)], Memoria(":memory:"))
        self.assertLess(sum(b - a for a, b in m.bloques), 8 * 60 + 5)

    def test_si_el_analisis_se_atasca_suena_la_radio(self):
        audio = sonido(150, 9)
        g = Guion([(0, 150)])
        m = g.motor = Motor(g, g, Memoria(":memory:"), musica_=SINT)
        m.entra(audio.tobytes())
        sale = np.frombuffer(m.sacar(), np.int16).reshape(-1, 2)[m.retraso:]
        self.assertTrue(np.array_equal(sale[SR:], audio[SR:len(sale)]))


if __name__ == "__main__":
    unittest.main()
