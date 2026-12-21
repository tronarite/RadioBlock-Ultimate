"""De audio a palabras con su hora (faster-whisper). Usa la grafica si puede y, si no, la CPU."""
from __future__ import annotations

import os
import threading
from pathlib import Path

import numpy as np


def _librerias_cuda() -> None:
    """En Windows, las de `pip install nvidia-cublas-cu12 nvidia-cudnn-cu12` no se encuentran solas."""
    try:
        import nvidia
    except ImportError:
        return
    for d in (str(b) for p in nvidia.__path__ for b in Path(p).glob("*/bin")):
        os.environ["PATH"] = d + os.pathsep + os.environ["PATH"]


class Oido:
    def __init__(self, modelo: str = "small", idioma: str = "es", dispositivo: str = "auto", hilos: int = 4):
        _librerias_cuda()
        from faster_whisper import WhisperModel

        self.idioma, self.turno = idioma, threading.Lock()    # un solo modelo para todas las emisoras
        for d in (["cuda", "cpu"] if dispositivo == "auto" else [dispositivo]):
            try:
                self.m = WhisperModel(modelo, device=d, cpu_threads=hilos,
                                      compute_type="int8_float16" if d == "cuda" else "int8")
                self.palabras(np.zeros(16000, np.float32), vad=False)   # sin librerias de CUDA falla aqui, no al cargar
                self.dispositivo = d
                return
            except Exception as e:
                if d == "cpu" or dispositivo != "auto":
                    raise
                print(f"sin grafica ({str(e)[:60]}); se usa la CPU", flush=True)

    def palabras(self, pcm: np.ndarray, vad: bool = True) -> list[tuple[float, float, str]]:
        """[(inicio_s, fin_s, palabra)] de un trozo mono float32 a 16 kHz."""
        with self.turno:
            segs, _ = self.m.transcribe(pcm, language=self.idioma, beam_size=1, temperature=0.0, vad_filter=vad,
                                        word_timestamps=True, condition_on_previous_text=False, max_new_tokens=220)
            return [(w.start, w.end, w.word) for s in segs for w in (s.words or [])]
