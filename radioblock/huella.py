"""Huella acústica (tipo Shazam): reconoce un audio que ya ha sonado, esté donde esté dentro de la ventana.

Solo coincide el mismo audio (el mismo anuncio grabado), no uno parecido.
"""
from __future__ import annotations

import numpy as np
from scipy.ndimage import maximum_filter

SR = 16000
N_FFT, SALTO = 1024, 256
FRAME_S = SALTO / SR                # 16 ms por frame
BINS = slice(8, 330)                # 125 Hz - 5,1 kHz: lo que sobrevive a cualquier códec de radio
VECINOS = (15, 21)                  # un pico es el máximo de ±7 bins y ±10 frames
PAREJAS = 6
DT_MAX = 127
_VENTANA = np.hanning(N_FFT).astype(np.float32)


def huella(pcm: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """PCM float32 mono a 16 kHz -> (hashes uint32, frame de cada hash), sin orden particular."""
    vacia = np.zeros(0, np.uint32), np.zeros(0, np.int32)
    if len(pcm) < N_FFT * 4:
        return vacia
    tramas = np.lib.stride_tricks.sliding_window_view(pcm, N_FFT)[::SALTO]
    esp = np.log(np.abs(np.fft.rfft(tramas * _VENTANA, axis=1))[:, BINS].T.astype(np.float32) + 1e-3)
    # umbral por frame y no global: así la huella no cambia según lo que suene alrededor
    es_pico = (maximum_filter(esp, size=VECINOS) == esp) & (esp > esp.mean(axis=0) + 0.5) & (esp > -3)
    t, f = np.nonzero(es_pico.T)    # ordenados por tiempo
    h, ts = [], []
    for k in range(1, PAREJAS + 1):
        dt = t[k:] - t[:-k]
        ok = (dt >= 1) & (dt <= DT_MAX)
        h.append(((f[:-k] << 16) | (f[k:] << 7) | dt)[ok].astype(np.uint32))
        ts.append(t[:-k][ok].astype(np.int32))
    return (np.concatenate(h), np.concatenate(ts)) if h else vacia
