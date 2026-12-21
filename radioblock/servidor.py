"""Alrededor del motor: recibe la emisora por internet, emite el resultado en MP3 y sirve la pagina."""
from __future__ import annotations

import datetime as dt
import glob
import json
import os
import queue
import shutil
import subprocess
import threading
import time
from collections import deque
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from .memoria import TROZO_S, Memoria
from .motor import SR, Motor

SIN_DATOS_S = 30             # conexion abierta por la que no llega nada: se corta y se vuelve a llamar
WEB = Path(__file__).with_name("web")


def ffmpeg() -> str:
    exe = shutil.which("ffmpeg") or next(iter(glob.glob(os.path.expandvars(
        r"%LOCALAPPDATA%\Microsoft\WinGet\Packages\Gyan.FFmpeg*\**\bin\ffmpeg.exe"), recursive=True)), None)
    if not exe:
        raise SystemExit("Falta ffmpeg (en Windows: winget install Gyan.FFmpeg)")
    return exe


class Emisora:
    def __init__(self, clave: str, nombre: str, url: str, oido, clasificador, datos: Path):
        self.clave, self.nombre, self.url = clave, nombre, url
        self.mem = Memoria(datos / f"{clave}.db")
        self.motor = Motor(oido, clasificador, self.mem)
        self.conectado, self.oyentes, self.cerrojo = False, set(), threading.Lock()
        self.ultimos: deque[bytes] = deque(maxlen=12)    # unos 3 s, para que un oyente nuevo arranque al momento
        self._abrir_mp3()
        for tarea in (self._recibir, self._analizar):
            threading.Thread(target=tarea, daemon=True).start()

    def di(self, texto: str) -> None:
        print(f"[{dt.datetime.now():%d/%m %H:%M:%S}] {self.nombre}: {texto}", flush=True)

    # ------------------------------------------------------------ entrada
    def _recibir(self) -> None:
        espera = 2
        while True:
            red = ["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "10"]
            p = subprocess.Popen([ffmpeg(), "-loglevel", "quiet", *(red if self.url.startswith("http") else ["-re"]),
                                  "-i", self.url, "-vn", "-ac", "2", "-ar", str(SR), "-f", "s16le", "-"],
                                 stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
            inicio = self.ultimo = time.time()
            threading.Thread(target=self._vigilar, args=(p,), daemon=True).start()
            while len(x := p.stdout.read(SR)) == SR:     # un cuarto de segundo
                self.ultimo, self.conectado = time.time(), True
                self.motor.entra(x)
                antes = self.motor.mudo
                self._emitir(self.motor.sacar())
                if self.motor.mudo != antes:
                    self.di("empiezan los anuncios: musica" if self.motor.mudo else "vuelve la radio")
            p.kill()
            p.wait()
            self.conectado = False
            espera = 2 if time.time() - inicio > 60 else min(espera * 2, 60)
            self.di(f"sin senal; reintento en {espera} s")
            time.sleep(espera)

    def _vigilar(self, p) -> None:
        while p.poll() is None:
            if time.time() - self.ultimo > SIN_DATOS_S:
                p.kill()
            time.sleep(1)

    def _analizar(self) -> None:
        saltos = 0
        while True:
            try:
                if not self.motor.analizar():
                    time.sleep(0.5)
                elif self.motor.saltos > saltos:
                    saltos = self.motor.saltos
                    self.di("el equipo no da abasto: un trozo suena sin analizar (prueba con --modelo base o menos emisoras)")
            except Exception as e:                       # la radio sigue sonando aunque falle el analisis
                self.di(f"fallo al analizar ({e!r}); se salta ese trozo")
                self.motor.saltar()
                time.sleep(5)

    # ------------------------------------------------------------ salida
    def _abrir_mp3(self) -> None:
        self.mp3 = subprocess.Popen([ffmpeg(), "-loglevel", "quiet", "-f", "s16le", "-ar", str(SR), "-ac", "2", "-i", "-",
                                     "-c:a", "libmp3lame", "-b:a", "128k", "-flush_packets", "1", "-f", "mp3", "-"],
                                    stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        threading.Thread(target=self._repartir, args=(self.mp3,), daemon=True).start()

    def _emitir(self, pcm: bytes) -> None:
        try:
            self.mp3.stdin.write(pcm)
            self.mp3.stdin.flush()
        except OSError:
            self.di("se cayo el codificador MP3; se relanza")
            self.mp3.kill()
            self._abrir_mp3()

    def _repartir(self, p) -> None:
        while x := p.stdout.read1(4096):
            with self.cerrojo:
                self.ultimos.append(x)
                for q in self.oyentes:
                    if q.full():                         # oyente lento: pierde lo mas viejo, no frena a los demas
                        q.get_nowait()
                    q.put_nowait(x)

    def escuchar(self):
        q: queue.Queue = queue.Queue(maxsize=128)
        with self.cerrojo:
            for x in self.ultimos:
                q.put_nowait(x)
            self.oyentes.add(q)
        try:
            while True:
                yield q.get(timeout=120)
        except queue.Empty:
            pass
        finally:
            with self.cerrojo:
                self.oyentes.discard(q)

    def estado(self) -> dict:
        m, ahora = self.motor, time.time()
        hoy = dt.datetime.now().replace(hour=0, minute=0, second=0, microsecond=0).timestamp()
        bloques = [(max(a, hoy), b) for a, b in self.mem.bloques(hoy)]
        return dict(clave=self.clave, nombre=self.nombre, conectado=self.conectado, oyentes=len(self.oyentes),
                    retraso_s=round(m.retraso / SR), empieza_en_s=max(0, round(-m.pos / SR)),
                    musica_desde_s=round(m.pos / SR - m.desde) if m.mudo else None,
                    minutos_hoy=round(sum(b - a for a, b in bloques) / 60), bloques_hoy=bloques[::-1],
                    minutos_conocidos=round(len(self.mem) * TROZO_S / 60), ahora=ahora)


def servir(host: str, puerto: int, emisoras: dict[str, Emisora]) -> None:
    class Peticion(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def _enviar(self, tipo: str, cuerpo: bytes) -> None:
            self.send_response(200)
            self.send_header("Content-Type", tipo)
            self.send_header("Content-Length", str(len(cuerpo)))
            self.send_header("Cache-Control", "no-cache")
            self.end_headers()
            self.wfile.write(cuerpo)

        def do_GET(self):
            ruta = self.path.split("?")[0].strip("/")
            clave, _, resto = ruta.partition("/")
            try:
                if ruta == "":
                    self._enviar("text/html; charset=utf-8", (WEB / "index.html").read_bytes())
                elif ruta == "icono.svg":
                    self._enviar("image/svg+xml", (WEB / "icono.svg").read_bytes())
                elif ruta == "estado.json":
                    self._enviar("application/json", json.dumps([e.estado() for e in emisoras.values()]).encode())
                elif clave in emisoras and resto == "directo.mp3":
                    self.send_response(200)
                    self.send_header("Content-Type", "audio/mpeg")
                    self.send_header("Cache-Control", "no-cache")
                    self.end_headers()
                    for x in emisoras[clave].escuchar():
                        self.wfile.write(x)
                else:
                    self.send_error(404)
            except ConnectionError:
                pass

    class Servidor(ThreadingHTTPServer):
        daemon_threads = True
        allow_reuse_address = os.name != "nt"            # en Windows dejaria arrancar dos en el mismo puerto

    with Servidor((host, puerto), Peticion) as s:
        print(f"Listo: http://{'localhost' if host in ('0.0.0.0', '127.0.0.1') else host}:{puerto}/", flush=True)
        s.serve_forever()
