"""Lo aprendido: huellas de los bloques silenciados, en trozos de 5 s. No hay cunas ni catalogo que cuidar.

Cuando un trozo guardado vuelve a sonar se reconoce al instante, aunque el texto no parezca un anuncio.
Cada vez que suena, el texto de alrededor vota si aquello era publicidad (`si`) o no (`no`): lo que se
guardo por error (una sintonia, un corte de noticias) pierde la votacion solo y se borra.
"""
from __future__ import annotations

import sqlite3
import time
from pathlib import Path

import numpy as np

TROZO_S = 5.0
VOTOS = 12            # coincidencias alineadas para dar por reconocido un trozo (el azar no pasa de 3)
MIN_HUELLAS = 60      # trozos casi mudos: no identifican nada
OLVIDO_DIAS = 60


class Memoria:
    def __init__(self, ruta: str | Path):
        self.bd = sqlite3.connect(str(ruta), check_same_thread=False, isolation_level=None)
        self.bd.executescript("""PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
            CREATE TABLE IF NOT EXISTS trozo(id INTEGER PRIMARY KEY, si INTEGER, no INTEGER, visto REAL,
                                             hashes BLOB, frames BLOB);
            CREATE TABLE IF NOT EXISTS bloque(ini REAL, fin REAL);""")
        self.bd.execute("DELETE FROM trozo WHERE visto<?", (time.time() - OLVIDO_DIAS * 86400,))
        self.voto = {i: [s, n] for i, s, n in self.bd.execute("SELECT id,si,no FROM trozo")}
        self._indexar()

    def __len__(self) -> int:
        return len(self.voto)

    def _indexar(self) -> None:
        h, f, q = [], [], []
        for i, a, b in self.bd.execute("SELECT id,hashes,frames FROM trozo"):
            h.append(np.frombuffer(a, np.uint32))
            f.append(np.frombuffer(b, np.uint16).astype(np.int32))
            q.append(np.full(len(h[-1]), i, np.int32))
        h, f, q = (np.concatenate(x) if x else np.zeros(0, t) for x, t in ((h, np.uint32), (f, np.int32), (q, np.int32)))
        o = np.argsort(h, kind="stable")
        self.h, self.f, self.q = h[o], f[o], q[o]

    def buscar(self, hashes: np.ndarray, frames: np.ndarray) -> list[tuple[int, int]]:
        """[(id, frame en que empieza)] de los trozos conocidos que suenan en estas huellas."""
        a, b = np.searchsorted(self.h, hashes, "left"), np.searchsorted(self.h, hashes, "right")
        n = b - a
        if not n.sum():
            return []
        cual = np.repeat(np.arange(len(n)), n)
        pos = np.arange(n.sum()) - np.repeat(np.cumsum(n) - n, n) + a[cual]
        clave = (self.q[pos].astype(np.int64) << 32) + (frames[cual].astype(np.int64) - self.f[pos] + (1 << 30))
        k, v = np.unique(clave, return_counts=True)
        vec = v.copy()                                        # el desfase puede caer entre dos frames
        for d in (-1, 1):
            j = np.minimum(np.searchsorted(k, k + d), len(k) - 1)
            vec += np.where(k[j] == k + d, v[j], 0)
        mejor: dict[int, tuple[int, int]] = {}
        for i in np.nonzero(vec >= VOTOS)[0]:
            t = int(k[i] >> 32)
            if vec[i] > mejor.get(t, (0, 0))[0]:
                mejor[t] = (int(vec[i]), int((k[i] & 0xFFFFFFFF) - (1 << 30)))
        return [(t, f0) for t, (_v, f0) in mejor.items()]

    def valor(self, i: int) -> float:
        """De 1 (siempre ha sido anuncio) a -1."""
        si, no = self.voto.get(i, (1, 1))
        return (si - no) / (si + no)

    def votar(self, i: int, anuncio: bool, ahora: float) -> None:
        v = self.voto.get(i)
        if v is None:
            return
        v[0 if anuncio else 1] += 1
        if v[1] > v[0] + 1:
            del self.voto[i]
            self.bd.execute("DELETE FROM trozo WHERE id=?", (i,))
        else:
            self.bd.execute("UPDATE trozo SET si=?,no=?,visto=? WHERE id=?", (*v, ahora, i))

    def aprender(self, trozos: list[tuple[np.ndarray, np.ndarray]], ahora: float) -> int:
        """Guarda trozos nuevos: (hashes, frames desde el principio del trozo)."""
        n = 0
        for h, f in trozos:
            if len(h) < MIN_HUELLAS:
                continue
            # nace con dos votos: ya ha pasado por la decision del bloque entero
            c = self.bd.execute("INSERT INTO trozo(si,no,visto,hashes,frames) VALUES(2,0,?,?,?)",
                                (ahora, h.astype(np.uint32).tobytes(), f.astype(np.uint16).tobytes()))
            self.voto[c.lastrowid] = [2, 0]
            n += 1
        if n:
            self._indexar()
        return n

    def anotar_bloque(self, ini: float, fin: float) -> None:
        self.bd.execute("INSERT INTO bloque VALUES(?,?)", (ini, fin))

    def bloques(self, desde: float) -> list[tuple[float, float]]:
        return self.bd.execute("SELECT ini,fin FROM bloque WHERE fin>? ORDER BY ini", (desde,)).fetchall()
