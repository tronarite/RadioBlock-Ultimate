"""Prueba del Registro de servicio.py cuando no puede apuntar un silencio en el CSV: el archivo abierto en
Excel (Windows lo bloquea), el disco lleno o la ruta ocupada. Lo llama el Motor en mitad del directo, asi
que no puede lanzar: avisa en el log (con la linea que no pudo escribir) y sigue. Carpeta temporal.

  python pruebas/prueba_registro.py
"""
import shutil
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import servicio  # noqa: E402

FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def silencio(r: servicio.Registro, a: float, b: float) -> str | None:
    try:
        r.al_cambiar(True, a, [7])
        r.al_cambiar(False, b, [])
        return None
    except Exception as e:
        return repr(e)


def main() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="prueba_registro_"))
    try:
        reloj = servicio.Reloj()
        reloj.anclar(0, 1_700_000_000)
        csv = tmp / "silencios.csv"
        r = servicio.Registro(csv, reloj)
        ok(silencio(r, 10, 40) is None and len(csv.read_text().splitlines()) == 1, "un silencio normal se apunta")

        r.ruta = tmp / "ocupada"
        r.ruta.mkdir()          # la ruta es una carpeta: abrirla para escribir falla como con el archivo bloqueado
        e = silencio(r, 100, 130)
        ok(e is None, f"si no puede escribir no lanza excepcion ({e or 'sigue'})")
        ok(r.ini is None, "y el silencio no se queda abierto")

        r.ruta = csv
        ok(silencio(r, 200, 230) is None and len(csv.read_text().splitlines()) == 2, "luego vuelve a apuntar")
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    if FALLOS:
        print(f"prueba_registro: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_registro: correcta", flush=True)


if __name__ == "__main__":
    main()
