"""El motor: entra audio de la radio y sale el mismo audio, con retraso, con musica suave en vez de anuncios.

    audio -> palabras -> evidencia cada 5 s  \\
                                              +-> decision por bloques -> musica
    audio -> huellas  -> memoria             /          |
                            ^---------- se aprende el bloque silenciado

El tiempo se cuenta en segundos de emision recibida (muestra / SR). `analizar` y `sacar` pueden ir en hilos
distintos: si el analisis se retrasa, la radio suena tal cual (nunca se queda muda por un fallo nuestro).
"""
from __future__ import annotations

import threading
import time
from collections import deque

import numpy as np
from scipy.signal import resample_poly

from . import huella as H

SR = 48000                   # salida estereo; el analisis usa mono a SR/3
RETRASO_S = 60.0
TROZO_MIN_S, TROZO_MAX_S = 14.0, 20.0    # el analisis corta por la pausa mas silenciosa entre ambos
PASO_S = 5.0                 # una decision cada 5 s...
VENTANA_S = 20.0             # ...mirando 20 s de texto
CAMBIO = 5.0                 # lo que cuesta cambiar de programa a anuncio o al reves
SESGO = 0.0
PESO_MEMORIA = 4.0
BLOQUE_MAX_S, HORA_MAX_S = 8 * 60.0, 25 * 60.0     # fusibles
RAMPA_S = 0.4


def decidir(e: np.ndarray, desde: bool, cambio: float = CAMBIO) -> np.ndarray:
    """Camino mas probable (Viterbi de dos estados) para las evidencias `e`, viniendo del estado `desde`."""
    d = np.array([cambio, 0.0]) if desde else np.array([0.0, cambio])
    d, atras = -d, np.zeros((len(e), 2), int)
    for i, x in enumerate(e):
        m = np.array([[d[0], d[1] - cambio * (i > 0)], [d[0] - cambio * (i > 0), d[1]]])
        atras[i] = m.argmax(1)
        d = m.max(1) + (-x / 2, x / 2)
    s = np.zeros(len(e), bool)
    k = int(d.argmax())
    for i in range(len(e) - 1, -1, -1):
        s[i] = k
        k = atras[i, k]
    return s


def musica(segundos_acorde: float = 4.0) -> np.ndarray:
    """La sintonia: cuatro acordes suaves de piano electrico en bucle. Se genera aqui; no hay ningun archivo."""
    n = int(segundos_acorde * SR)
    sale = np.zeros((4 * n, 2), np.float32)
    t = np.arange(2 * n) / SR
    for i, notas in enumerate(((48, 64, 67, 71, 74), (45, 60, 64, 67, 71), (41, 60, 64, 69, 72), (43, 59, 62, 65, 69))):
        orden = [notas[0], *notas[1:], *notas[-2:0:-1]]
        for j, m in enumerate(orden):
            f = 440 * 2 ** ((m - 69) / 12)
            env = np.minimum(t / 0.03, 1) * np.exp(-t * (0.9 if j == 0 else 1.5))
            y = env * (np.sin(2 * np.pi * f * t) + 0.25 * np.exp(-3 * t) * np.sin(4 * np.pi * f * t))
            y *= np.clip((t[-1] - t) / 0.5, 0, 1) * (1.0 if j == 0 else 0.55)
            pan = 0.5 + 0.22 * np.sin(j * 1.9)
            q = (np.arange(len(y)) + i * n + int(j * n / len(orden))) % len(sale)
            sale[q, 0] += y * (1 - pan)
            sale[q, 1] += y * pan
    return (sale / np.sqrt((sale ** 2).mean())).astype(np.float32)      # volumen medio 1


class Motor:
    def __init__(self, oido, clasificador, memoria, retraso_s: float = RETRASO_S, musica_=None, hora=time.time):
        self.oido, self.clas, self.mem, self.hora = oido, clasificador, memoria, hora
        self.retraso = int(retraso_s * SR)
        self.cerrojo = threading.Lock()
        self.buf: deque[np.ndarray] = deque()            # int16 (n, 2)
        self.base = self.n = 0                           # muestras en buf: [base, n)
        self.pos = -self.retraso                         # lo siguiente que sale
        self.ana = 0                                     # analizado hasta aqui
        self.sint = musica() if musica_ is None else musica_
        self.vol, self.gan, self.i_mus = 1500.0, 0.0, 0
        self.pal: list[tuple[float, float, str]] = []    # palabras recientes
        self.texto: dict[int, float] = {}                # paso -> evidencia del texto
        self.vistos: list[list] = []                     # [id, inicio_s, votado] de trozos reconocidos
        self.hist: list[tuple[np.ndarray, np.ndarray]] = []   # huellas recientes con frame absoluto
        self.cambios: list[tuple[float, bool]] = []      # decisiones por aplicar, en orden
        self.mudo, self.desde, self.fusible = False, 0.0, False
        self.saltos = 0                                  # veces que el equipo no ha dado abasto
        self.bloques: list[tuple[float, float]] = []     # bloques ya emitidos
        self.pend: list[tuple[float, float]] = []        # los que faltan por aprender
        self.recientes: deque[tuple[float, float]] = deque(maxlen=400)

    # ------------------------------------------------------------ audio
    def entra(self, pcm: bytes) -> None:
        x = np.frombuffer(pcm, np.int16).reshape(-1, 2)
        with self.cerrojo:
            self.buf.append(x)
            self.n += len(x)

    def _leer(self, a: int, b: int) -> np.ndarray:
        with self.cerrojo:
            q, trozos = self.base, []
            for x in self.buf:
                if q + len(x) > a and q < b:
                    trozos.append(x[max(0, a - q):b - q])
                q += len(x)
        return np.concatenate(trozos) if trozos else np.zeros((0, 2), np.int16)

    def _mono(self, a: int, b: int) -> np.ndarray:
        x = self._leer(a, b).astype(np.float32).mean(1) / 32768
        return resample_poly(x, 1, 3).astype(np.float32)

    # ------------------------------------------------------------ analisis
    def analizar(self) -> bool:
        """Analiza el siguiente trozo si ya ha llegado. Devuelve si ha hecho algo."""
        if self.n - self.ana < TROZO_MAX_S * SR:
            return False
        if self.n - self.ana > self.retraso:             # vamos tarde: se salta y suena la radio tal cual
            self.saltar()
            self.saltos += 1
        self._aprender()
        a = self.ana
        previo = min(a - self.base, int(5 * SR)) // (3 * H.SALTO) * (3 * H.SALTO)
        x = self._mono(a - previo, a + int(TROZO_MAX_S * SR))
        q = previo // 3
        corte = q + self._pausa(x[q:], TROZO_MIN_S, TROZO_MAX_S)
        corte = corte // H.SALTO * H.SALTO
        x, ini, fin = x[:corte], a / SR, (a + (corte - q) * 3) / SR
        for p0, p1, w in self.oido.palabras(x[q:]):
            self.pal.append((ini + p0, ini + p1, w))
        self._reconocer(x, a - previo, q)
        self._evidencia(ini, fin)
        self.ana = a + (corte - q) * 3
        self._decidir(fin)
        return True

    def saltar(self) -> None:
        """Deja sin analizar lo atrasado: sonara la radio tal cual."""
        self.ana = max(self.ana, (self.n - int(TROZO_MAX_S * SR)) // (3 * H.SALTO) * (3 * H.SALTO))

    @staticmethod
    def _pausa(x: np.ndarray, desde_s: float, hasta_s: float, centro_s: float | None = None) -> int:
        """Muestra (16 kHz) del punto mas silencioso entre dos segundos de x."""
        m = 1600                                          # tramos de 0,1 s; se mira la media de 0,3
        a, b = max(0, int(desde_s * H.SR)), min(len(x), int(hasta_s * H.SR))
        k = (b - a) // m
        if k < 3:
            return a
        db = 10 * np.log10((x[a:a + k * m].reshape(k, m) ** 2).mean(1) + 1e-9)
        db = np.convolve(db, np.ones(3) / 3, "valid")
        if centro_s is not None:
            db = db + 1.5 * abs((a + (np.arange(len(db)) + 1.5) * m) / H.SR - centro_s)
        return int(a + (db.argmin() + 1.5) * m)

    def _reconocer(self, x: np.ndarray, muestra0: int, q: int) -> None:
        h, f = H.huella(x)
        f0 = muestra0 // (3 * H.SALTO)
        for i, fr in self.mem.buscar(h, f):
            t = (f0 + fr) * H.FRAME_S
            if not any(v[0] == i and abs(v[1] - t) < 2 for v in self.vistos):
                self.vistos.append([i, t, False])
        nuevo = f >= q // H.SALTO
        self.hist.append((h[nuevo], f[nuevo] + f0))

    def _evidencia(self, ini: float, fin: float) -> None:
        medio = np.array([(a + b) / 2 for a, b, _ in self.pal])
        ks = [k for k in range(int((ini - VENTANA_S / 2) // PASO_S), int((fin - 4) // PASO_S) + 1) if k >= 0]
        textos = ["".join(self.pal[i][2] for i in np.nonzero(abs(medio - k * PASO_S) <= VENTANA_S / 2)[0]).strip()
                  for k in ks]
        self.texto.update(zip(ks, self.clas.evidencia(textos)))
        viejo = fin - 15 * 60
        self.pal = [p for p in self.pal if p[1] > fin - 2 * VENTANA_S]
        self.texto = {k: v for k, v in self.texto.items() if k * PASO_S > viejo}
        self.vistos = [v for v in self.vistos if v[1] > viejo]
        self.hist = [(h, f) for h, f in self.hist if len(f) and f[-1] * H.FRAME_S > viejo]

    def _recuerdo(self, k: int) -> float:
        a, b = (k - .5) * PASO_S, (k + .5) * PASO_S
        s = sum(max(0.0, min(b, t + PASO_S) - max(a, t)) * self.mem.valor(i) for i, t, _ in self.vistos)
        return PESO_MEMORIA * float(np.clip(s / PASO_S, -1, 1))

    def _decidir(self, fin: float) -> None:
        pos = self.pos / SR
        k0, k1 = max(0, int(np.ceil(pos / PASO_S))), max(self.texto, default=-1)
        ks = list(range(k0, k1 + 1))
        if not ks:
            return
        e = np.array([np.clip(self.texto.get(k, 0.0) + SESGO + self._recuerdo(k), -4, 4) for k in ks])
        s = decidir(e, self.mudo)
        cambios, antes = [], self.mudo
        for k, v in zip(ks, s):
            if v != antes:
                cambios.append((self._borde((k - .5) * PASO_S, fin), bool(v)))
                antes = v
        self.cambios = cambios

    def _borde(self, t: float, fin: float) -> float:
        """Lleva un cambio a la pausa cercana mas silenciosa, para no cortar palabras."""
        a = max(self.base / SR, self.pos / SR, t - 3.5)
        b = min(fin, t + 3.5)
        if b - a < 1:
            return t
        i = int(a * SR)
        return i / SR + self._pausa(self._mono(i, int(b * SR)), 0, b - a, t - a) / H.SR

    # ------------------------------------------------------------ aprendizaje
    def _aprender(self) -> None:
        """Con los bloques ya emitidos: votan los trozos reconocidos y se guarda lo que no se conocia."""
        ahora, nuevos = self.hora(), []
        while self.pend:
            a, b = self.pend.pop(0)
            v = [x for k, x in self.texto.items() if a <= k * PASO_S <= b]
            anuncio = bool(v) and float(np.mean(v)) > 0  # el texto manda: la memoria no se da la razon a si misma
            dentro = [x for x in self.vistos if a - 2 <= x[1] and x[1] + PASO_S <= b + 2]
            for x in dentro:
                if not x[2]:
                    self.mem.votar(x[0], anuncio, ahora)
                    x[2] = True
            if not anuncio or not self.hist:
                continue
            h, f = (np.concatenate(z) for z in zip(*self.hist))
            inicios = [a + i * PASO_S for i in range(int((b - a) // PASO_S))]
            if inicios and b - (inicios[-1] + PASO_S) > 1:
                inicios.append(b - PASO_S)
            for t in inicios:
                if sum(max(0.0, min(t, u) + PASO_S - max(t, u)) for _i, u, _ in dentro) >= PASO_S / 2:
                    continue
                f0 = int(t / H.FRAME_S)
                m = (f >= f0) & (f < f0 + PASO_S / H.FRAME_S)
                nuevos.append((h[m], f[m] - f0))
        if nuevos:
            self.mem.aprender(nuevos, ahora)
        abierto = self.desde if self.mudo else np.inf
        for x in self.vistos:                            # reconocido pero no silenciado: voto en contra
            if not x[2] and x[1] + PASO_S + 5 < min(self.pos / SR, abierto):
                self.mem.votar(x[0], False, ahora)
                x[2] = True

    # ------------------------------------------------------------ salida
    def _cambiar(self, mudo: bool, t: float) -> None:
        if mudo == self.mudo:
            return
        self.mudo = mudo
        if mudo:
            self.desde = t
            return
        self.recientes.append((self.desde, t))
        self.bloques.append((self.desde, t))
        if not self.fusible:
            self.pend.append((self.desde, t))
        ahora = self.hora() - self.retraso / SR          # hora a la que se emitio lo que esta saliendo
        self.mem.anotar_bloque(ahora - (t - self.desde), ahora)

    def _vigilar_fusibles(self, t: float) -> None:
        hora = sum(b - max(a, t - 3600) for a, b in self.recientes if b > t - 3600) + (t - self.desde)
        if t - self.desde > BLOQUE_MAX_S or hora > HORA_MAX_S:
            self.fusible = True
            self._cambiar(False, t)

    def sacar(self, todo: bool = False) -> bytes:
        """Audio que ya puede sonar. `todo` lo vacia sin esperar al retraso (solo para pruebas con archivos)."""
        m, sale = SR // 10, []
        while self.pos + m + (0 if todo else self.retraso) <= self.n:
            t = self.pos / SR
            quiere = self.mudo
            while self.cambios and self.cambios[0][0] <= t + RAMPA_S / 2:
                quiere = self.cambios.pop(0)[1]
            if self.fusible:
                self.fusible = quiere                    # tras saltar, no se silencia hasta que acabe ese bloque
                quiere = False
            if self.pos >= 0:
                self._cambiar(quiere, t)
                if self.mudo:
                    self._vigilar_fusibles(t)
            meta = 0.0 if self.mudo or self.pos < 0 else 1.0
            g1 = self.gan + float(np.clip(meta - self.gan, -0.1 / RAMPA_S, 0.1 / RAMPA_S))
            y = np.zeros((m, 2), np.float32)
            if self.pos + m > 0:
                x = self._leer(max(0, self.pos), self.pos + m).astype(np.float32)
                y[m - len(x):] = x
                if self.gan == g1 == 1 and (r := float(np.sqrt((x ** 2).mean()))) > 100:
                    self.vol += 0.02 * (r - self.vol)
            if self.gan < 1 or g1 < 1:
                g = np.linspace(self.gan, g1, m, dtype=np.float32)[:, None]
                q = np.arange(self.i_mus, self.i_mus + m) % len(self.sint)
                y = y * g + self.sint[q] * (1 - g) * min(self.vol * 0.4, 2500.0)
                self.i_mus += m
            else:
                self.i_mus = 0
            self.gan = g1
            self.pos += m
            sale.append(np.clip(y, -32768, 32767).astype(np.int16).tobytes())
        guarda = min(self.pos, self.ana) - 6 * SR
        with self.cerrojo:
            while self.buf and self.base + len(self.buf[0]) < guarda:
                self.base += len(self.buf.popleft())
        return b"".join(sale)
