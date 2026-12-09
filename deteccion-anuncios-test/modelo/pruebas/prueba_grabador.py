"""Prueba del Grabador de servicio.py cuando no puede guardar un clip: modelo.db bloqueada por otro proceso
(el ciclo borrando clips viejos, por ejemplo) o la carpeta de clips inaccesible. El directo no puede caerse
por eso: el clip se pierde, se avisa y se sigue grabando. Usa una carpeta de datos temporal.

  python pruebas/prueba_grabador.py      (tarda unos 6 s: espera el tiempo maximo de la base bloqueada)
"""
import os
import shutil
import sqlite3
import sys
import tempfile
from pathlib import Path

TMP = Path(tempfile.mkdtemp(prefix="prueba_grabador_"))
os.environ["RB_DATA"] = str(TMP)
os.environ.pop("RB_DB", None)
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import servicio  # noqa: E402
import store  # noqa: E402

FALLOS = []


def ok(cond: bool, texto: str) -> None:
    print(f"  [{'ok' if cond else 'FALLO'}] {texto}", flush=True)
    if not cond:
        FALLOS.append(texto)


def clip(g: servicio.Grabador, muestra: int) -> str | None:
    """Pasa un clip entero al grabador; None si no lanza excepcion, si no su descripcion."""
    datos = b"\x01\x00" * g.largo
    try:
        g.anadir(datos, muestra)
        return None
    except Exception as e:
        return repr(e)


def main() -> None:
    try:
        store.conn().close()      # crea modelo.db con su esquema
        g = servicio.Grabador("cadena_ser", servicio.Reloj())
        g.largo = servicio.SR     # clips de 1 s para la prueba
        filas = lambda: sqlite3.connect(str(store.DB_PATH)).execute("SELECT COUNT(*) FROM clips").fetchone()[0]

        ok(clip(g, 0) is None and filas() == 1, "un clip normal se guarda (fichero y fila)")

        otro = sqlite3.connect(str(store.DB_PATH), timeout=0)
        otro.execute("BEGIN EXCLUSIVE")
        e = clip(g, g.largo)
        ok(e is None, f"con modelo.db bloqueada no lanza excepcion ({e or 'sigue'})")
        otro.rollback()
        otro.close()
        ok(clip(g, 2 * g.largo) is None and filas() >= 2, "al soltarse el bloqueo vuelve a guardar")

        carpeta = g.carpeta
        g.carpeta = TMP / "no-existe" / "tampoco"
        e = clip(g, 3 * g.largo)
        ok(e is None, f"sin carpeta de clips no lanza excepcion ({e or 'sigue'})")
        ok((TMP / "no-existe" / "tampoco").is_dir(), "la carpeta que faltaba se vuelve a crear")
        tapon = TMP / "es-un-fichero"
        tapon.write_bytes(b"")
        g.carpeta = tapon     # no se puede crear la carpeta: tiene que avisar y seguir
        e = clip(g, 4 * g.largo)
        ok(e is None, f"con la carpeta imposible de crear no lanza excepcion ({e or 'sigue'})")
        ok(g.n == 0, "y no se queda acumulando el clip perdido")
        g.carpeta = carpeta
        ok(clip(g, 5 * g.largo) is None, "con la carpeta de vuelta sigue grabando")
        if g.c is not None:
            g.c.close()
    finally:
        shutil.rmtree(TMP, ignore_errors=True)
    if FALLOS:
        print(f"prueba_grabador: {len(FALLOS)} fallos", flush=True)
        sys.exit(1)
    print("prueba_grabador: correcta", flush=True)


if __name__ == "__main__":
    main()
