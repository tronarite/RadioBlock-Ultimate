"""Prueba de fingerprint.py (la huella del audio, base de todo lo demas) con audio sintetico: entradas vacias,
silencio, guardar y leer la huella (formato nuevo y viejo) y alinear el mismo audio en otro punto de la
ventana o a otra frecuencia de muestreo. Tarda unos segundos.

  python pruebas/prueba_huella.py
"""
import sys
import warnings
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import catalogo  # noqa: E402
import fingerprint as fp  # noqa: E402

SR = 22050
FALLOS = []


def melodia(segundos: float, semilla: int) -> np.ndarray:
    """Notas de 0,25 s a frecuencias al azar (como en prueba_repeticion.py)."""
    r = np.random.default_rng(semilla)
    t = np.arange(SR // 4 + 1) / SR
    notas = [0.3 * np.sin(2 * np.pi * r.uniform(200, 3000) * t) + 0.2 * np.sin(2 * np.pi * r.uniform(200, 3000) * t)
             for _ in range(int(segundos * 4) + 1)]
    return np.concatenate(notas)[:int(segundos * SR)].astype(np.float32)


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def main() -> None:
    warnings.simplefilter("ignore")      # librosa avisa con entradas mas cortas que n_fft
    rng = np.random.default_rng(0)
    ruido = lambda s: rng.uniform(-0.5, 0.5, int(s * SR)).astype(np.float32)

    ok(fp.fingerprint(np.zeros(0, np.float32), SR) == {}, "audio vacio: huella vacia")
    ok(fp.fingerprint(np.zeros(10, np.float32), SR) == {}, "10 muestras: huella vacia, sin excepcion")
    ok(fp.fingerprint(np.zeros(5 * SR, np.float32), SR) == {}, "silencio digital: huella vacia")

    anuncio = ruido(10)
    h = fp.fingerprint(anuncio, SR)
    ok(len(h) > 500, f"10 s de audio dan cientos de hashes ({len(h)})")
    ok(fp.bytes_to_fingerprint(fp.fingerprint_to_bytes(h)) == h, "guardar y leer la huella la deja igual")
    ok(fp.bytes_to_fingerprint(fp.fingerprint_to_bytes({})) == {}, "una huella vacia tambien")
    vieja = fp.bytes_to_fingerprint(np.array(sorted(h), dtype=np.uint32).tobytes())
    ok(set(vieja) == set(h) and not fp.has_timing(vieja), "el formato viejo se lee (sin tiempos)")
    ok(fp.align(vieja, h) is None, "y no se alinea (no sabe donde)")

    # el mismo anuncio (notas, como la musica de una cuna), 7 s dentro de una ventana de 30 s con otro audio.
    # 7 s no son un numero entero de frames: la rejilla del espectrograma se desplaza y solo sobrevive una parte
    # de los hashes (~27 %); vale con superar el umbral real del catalogo (10 %, minimo 25). Con ruido blanco
    # sobrevive ~9 %: es el peor caso posible y no se da en la radio.
    anuncio = melodia(10, 99)
    h = fp.fingerprint(anuncio, SR)
    ventana = np.concatenate([melodia(7, 1), anuncio, melodia(13, 2)])
    al = fp.align(h, fp.fingerprint(ventana, SR))
    umbral = catalogo.umbral_para(len(h))
    ok(al is not None and al[0] >= umbral, f"se alinea dentro de la ventana ({al[0] if al else None} hashes, umbral {umbral})")
    if al:
        ini_a, fin_a = al[1]
        ini_b, fin_b = al[2]
        ok(abs((ini_b - ini_a) - 7) < 0.1, f"y en su sitio: desfase {ini_b - ini_a:.2f} s (esperado 7)")
        ok(fin_a - ini_a > 9, f"cubriendo casi todo el anuncio ({fin_a - ini_a:.1f} de 10 s)")
    otro = fp.align(h, fp.fingerprint(melodia(30, 3), SR))
    ok(otro is None or otro[0] < umbral, f"audio distinto no alinea ({otro[0] if otro else 0} hashes, umbral {umbral})")

    import librosa
    a44 = librosa.resample(anuncio, orig_sr=SR, target_sr=44100)
    al44 = fp.align(h, fp.fingerprint(a44, 44100))
    ok(al44 is not None and al44[0] >= umbral, f"el mismo audio a 44100 Hz se alinea ({al44[0] if al44 else None} de {len(h)})")

    if FALLOS:
        print(f"prueba_huella: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_huella: correcta", flush=True)


if __name__ == "__main__":
    main()
