//! Alrededor del motor: recibe la emisora por internet, emite el resultado en MP3 y sirve la pagina.
//!
//! Referencia: radioblock/servidor.py. Hilos y `std::net` (un hilo por conexion); sin async. Los dos ffmpeg
//! (decodificar y codificar MP3) son procesos aparte, como en Python. Rutas: "/", "/icono.svg", "/estado.json",
//! "/{clave}/directo.mp3".

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use chrono::{Local, NaiveTime};
use serde_json::{Value, json};

use crate::memoria::{Memoria, TROZO_S};
use crate::motor::{Ajustes, Motor, SR};
use crate::tipos::{Clasificador, Oido, Res};

const PAGINA: &str = include_str!("../radioblock/web/index.html");
const ICONO: &[u8] = include_bytes!("../radioblock/web/icono.svg");

/// Conexion abierta por la que no llega nada: se corta y se vuelve a llamar.
const SIN_DATOS: Duration = Duration::from_secs(30);
const ESPERA_SOCKET: Duration = Duration::from_secs(60);
/// Un oyente se cierra si en este tiempo no hay nada que mandarle.
const SIN_EMISION: Duration = Duration::from_secs(120);

/// MP3 compartido por todos los oyentes: ~65 s a 128 kb/s.
const ANILLO: usize = 1 << 20;
/// Un oyente nuevo empieza ~10 s atras, para que arranque al momento y aguante baches.
const ARRANQUE: u64 = 10 * 16_000;
/// Bytes de una trama MP3 a 128 kb/s y 48 kHz.
const TRAMA: u64 = 384;

/// Ruta de ffmpeg (PATH o, en Windows, la carpeta de winget), o un error que dice como instalarlo.
pub fn ffmpeg() -> Res<PathBuf> {
    let exe = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Some(path) = std::env::var_os("PATH") {
        let dirs = std::env::split_paths(&path).filter(|d| !d.as_os_str().is_empty());
        if let Some(f) = dirs.map(|d| d.join(exe)).find(|f| f.is_file()) {
            return Ok(f);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let paquetes = PathBuf::from(local).join(r"Microsoft\WinGet\Packages");
        for d in std::fs::read_dir(paquetes).into_iter().flatten().flatten() {
            if d.file_name().to_string_lossy().to_lowercase().starts_with("gyan.ffmpeg")
                && let Some(f) = buscar_en_bin(&d.path(), 4)
            {
                return Ok(f);
            }
        }
    }
    Err("Falta ffmpeg (en Windows: winget install Gyan.FFmpeg)".into())
}

fn buscar_en_bin(dir: &Path, hondo: u8) -> Option<PathBuf> {
    let f = dir.join("bin").join("ffmpeg.exe");
    if f.is_file() {
        return Some(f);
    }
    let dentro = std::fs::read_dir(dir).ok()?.flatten().map(|d| d.path()).filter(|d| d.is_dir());
    if hondo == 0 { None } else { dentro.into_iter().find_map(|d| buscar_en_bin(&d, hondo - 1)) }
}

// ------------------------------------------------------------ anillo de salida

struct Anillo {
    datos: Box<[u8]>,
    total: u64, // bytes escritos desde el principio
}

impl Anillo {
    fn viejo(&self) -> u64 {
        self.total.saturating_sub(self.datos.len() as u64)
    }

    fn byte(&self, p: u64) -> u8 {
        self.datos[(p % self.datos.len() as u64) as usize]
    }

    /// Cabecera de trama MPEG1 capa III.
    fn cabecera(&self, p: u64) -> bool {
        p + 1 < self.total && self.byte(p) == 0xff && self.byte(p + 1) & 0xfe == 0xfa
    }

    /// Primera trama entera desde `p` (dos cabeceras seguidas, para no confundirse con los datos).
    fn alinear(&self, p: u64) -> u64 {
        (p..p + 2 * TRAMA).find(|&i| self.cabecera(i) && self.cabecera(i + TRAMA)).unwrap_or(p)
    }
}

/// Un solo anillo y una posicion por oyente: el lento no frena a nadie, salta a lo mas viejo que quede.
struct Directo {
    anillo: Mutex<Anillo>,
    hay: Condvar,
}

impl Directo {
    fn new() -> Self {
        let anillo = Anillo { datos: vec![0; ANILLO].into_boxed_slice(), total: 0 };
        Self { anillo: Mutex::new(anillo), hay: Condvar::new() }
    }

    fn publicar(&self, x: &[u8]) {
        let mut a = self.anillo.lock().unwrap();
        for trozo in x.chunks(ANILLO) {
            let i = (a.total % ANILLO as u64) as usize;
            let n = trozo.len().min(ANILLO - i);
            a.datos[i..i + n].copy_from_slice(&trozo[..n]);
            a.datos[..trozo.len() - n].copy_from_slice(&trozo[n..]);
            a.total += trozo.len() as u64;
        }
        self.hay.notify_all();
    }

    /// Posicion en la que empieza un oyente nuevo.
    fn entrada(&self) -> u64 {
        let a = self.anillo.lock().unwrap();
        a.alinear(a.total.saturating_sub(ARRANQUE).max(a.viejo()))
    }

    /// Lo siguiente desde `pos`, esperando si hace falta; `None` si no llega nada en `espera`.
    fn leer(&self, pos: &mut u64, espera: Duration) -> Option<Vec<u8>> {
        let a = self.anillo.lock().unwrap();
        let (a, _) = self.hay.wait_timeout_while(a, espera, |a| a.total <= *pos).unwrap();
        if a.total <= *pos {
            return None;
        }
        if *pos < a.viejo() {
            *pos = a.alinear(a.viejo());
        }
        let n = (a.total - *pos).min(32 * 1024);
        let x = (*pos..*pos + n).map(|i| a.byte(i)).collect();
        *pos += n;
        Some(x)
    }
}

// ------------------------------------------------------------ emisora

pub struct Emisora {
    clave: String,
    nombre: String,
    url: String,
    motor: Motor, // su memoria: motor.memoria()
    conectado: AtomicBool,
    oyentes: AtomicUsize,
    directo: Directo,
}

/// El ffmpeg que hace el MP3; `lanzado` evita relanzarlo sin parar si muere nada mas arrancar.
#[derive(Default)]
struct Codificador {
    hijo: Option<(Child, ChildStdin)>,
    lanzado: Option<Instant>,
}

/// Lo que se recuerda de una conexion a la siguiente.
#[derive(Default)]
struct Corte {
    /// Segundos de audio que la fuente suelta de golpe al conectar.
    rafaga: f64,
    /// Cuando se le dio al motor el ultimo audio.
    ultimo: Option<Instant>,
}

impl Corte {
    /// Segundos del principio de una conexion nueva que ya habiamos recibido.
    fn repetido(&self, ahora: Instant) -> f64 {
        self.ultimo.map_or(0.0, |u| (self.rafaga - (ahora - u).as_secs_f64()).max(0.0))
    }
}

/// Mata el proceso al salir de la conexion, tambien si es por un panic.
struct Entrada(Arc<Mutex<Child>>);

impl Drop for Entrada {
    fn drop(&mut self) {
        let mut p = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = p.kill();
        let _ = p.wait();
    }
}

impl Emisora {
    /// Abre `datos/{clave}.db` y arranca los hilos que reciben y analizan.
    pub fn nueva(
        clave: &str,
        nombre: &str,
        url: &str,
        oido: Arc<dyn Oido>,
        clas: Arc<dyn Clasificador>,
        datos: &Path,
    ) -> Res<Arc<Emisora>> {
        let mem = Arc::new(Memoria::abrir(datos.join(format!("{clave}.db")))?);
        let e = Arc::new(Emisora {
            clave: clave.into(),
            nombre: nombre.into(),
            url: url.into(),
            motor: Motor::new(oido, clas, mem, Ajustes::default()),
            conectado: AtomicBool::new(false),
            oyentes: AtomicUsize::new(0),
            directo: Directo::new(),
        });
        let (a, b) = (e.clone(), e.clone());
        thread::Builder::new().spawn(move || a.recibir())?;
        thread::Builder::new().spawn(move || b.analizar())?;
        Ok(e)
    }

    fn di(&self, texto: &str) {
        // sin println!: si la consola se cierra, los hilos no pueden morir por eso
        let _ = writeln!(io::stdout(), "[{}] {}: {texto}", Local::now().format("%d/%m %H:%M:%S"), self.nombre);
    }

    // -------------------------------------------------------- entrada
    fn recibir(self: Arc<Self>) {
        let (mut cod, mut corte, mut espera) = (Codificador::default(), Corte::default(), 2);
        loop {
            let inicio = Instant::now();
            match catch_unwind(AssertUnwindSafe(|| self.conexion(&mut cod, &mut corte))) {
                Ok(Ok(())) => {}
                Ok(Err(e)) => self.di(&format!("fallo al recibir ({e})")),
                Err(_) => self.di("fallo interno al recibir"),
            }
            self.conectado.store(false, SeqCst);
            espera = if inicio.elapsed() > Duration::from_secs(60) { 2 } else { (espera * 2).min(60) };
            self.di(&format!("sin senal; reintento en {espera} s"));
            thread::sleep(Duration::from_secs(espera));
        }
    }

    /// Una conexion con la emisora, hasta que se corta.
    fn conexion(self: &Arc<Self>, cod: &mut Codificador, corte: &mut Corte) -> Res<()> {
        let mut orden = Command::new(ffmpeg()?);
        orden.args(["-loglevel", "quiet"]);
        if self.url.starts_with("http") {
            orden.args(["-reconnect", "1", "-reconnect_streamed", "1", "-reconnect_delay_max", "10"]);
        } else {
            orden.arg("-re");
        }
        orden.args(["-i", &self.url, "-vn", "-ac", "2", "-ar", &SR.to_string(), "-f", "s16le", "-"]);
        let mut hijo = orden.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let mut llega = hijo.stdout.take().ok_or("ffmpeg sin salida")?;
        let entrada = Entrada(Arc::new(Mutex::new(hijo)));

        let ultimo = Arc::new(Mutex::new(Instant::now()));
        let (p, u) = (entrada.0.clone(), ultimo.clone());
        thread::Builder::new().spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(1));
                let mut p = p.lock().unwrap();
                if !matches!(p.try_wait(), Ok(None)) {
                    break;
                }
                if u.lock().unwrap().elapsed() > SIN_DATOS {
                    let _ = p.kill();
                }
            }
        })?;

        let mut x = vec![0u8; SR]; // un cuarto de segundo
        let (mut primero, mut recibido, mut sobra, mut medida) = (None, 0.0, 0.0, false);
        while llega.read_exact(&mut x).is_ok() {
            let ahora = Instant::now();
            *ultimo.lock().unwrap() = ahora;
            self.conectado.store(true, SeqCst);
            let t0 = *primero.get_or_insert_with(|| {
                sobra = corte.repetido(ahora);
                ahora
            });
            let t = (ahora - t0).as_secs_f64();
            recibido += 0.25;
            if !medida && t >= 10.0 {
                (corte.rafaga, medida) = ((recibido - t).max(0.0), true);
            }
            // La fuente repite su rafaga al reconectar. Solo se descarta al principio (llega de golpe): si
            // esta vez no la manda, se pierden como mucho 5 s.
            if sobra >= 0.25 && t < 5.0 {
                sobra -= 0.25;
                continue;
            }
            corte.ultimo = Some(ahora);
            self.motor.entra(&x);
            let antes = self.motor.mudo();
            let sale = self.motor.sacar(false);
            self.emitir(cod, &sale);
            let mudo = self.motor.mudo();
            if mudo != antes {
                self.di(if mudo { "empiezan los anuncios: musica" } else { "vuelve la radio" });
            }
        }
        Ok(())
    }

    fn analizar(self: Arc<Self>) {
        let mut saltos = 0;
        loop {
            let fallo = match catch_unwind(AssertUnwindSafe(|| self.motor.analizar())) {
                Ok(Ok(false)) => {
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }
                Ok(Ok(true)) => {
                    let s = self.motor.estado().saltos;
                    if s > saltos {
                        saltos = s;
                        self.di(
                            "el equipo no da abasto: un trozo suena sin analizar (prueba con --modelo base o menos emisoras)",
                        );
                    }
                    continue;
                }
                Ok(Err(e)) => e.to_string(),
                Err(_) => "error interno".into(),
            };
            // la radio sigue sonando aunque falle el analisis
            self.di(&format!("fallo al analizar ({fallo}); se salta ese trozo"));
            let _ = catch_unwind(AssertUnwindSafe(|| self.motor.saltar()));
            thread::sleep(Duration::from_secs(5));
        }
    }

    // -------------------------------------------------------- salida
    fn abrir_mp3(self: &Arc<Self>) -> Res<(Child, ChildStdin)> {
        let sr = SR.to_string();
        let mut hijo = Command::new(ffmpeg()?)
            .args(["-loglevel", "error", "-f", "s16le", "-ar", &sr, "-ac", "2", "-i", "-"])
            .args(["-c:a", "libmp3lame", "-b:a", "128k", "-flush_packets", "1", "-f", "mp3", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (Some(entra), Some(mut sale)) = (hijo.stdin.take(), hijo.stdout.take()) else {
            return Err("ffmpeg sin tuberias".into());
        };
        let yo = self.clone();
        thread::Builder::new().spawn(move || {
            let mut x = [0u8; 4096];
            while let Ok(n @ 1..) = sale.read(&mut x) {
                yo.directo.publicar(&x[..n]);
            }
        })?;
        Ok((hijo, entra))
    }

    fn emitir(self: &Arc<Self>, cod: &mut Codificador, pcm: &[u8]) {
        if pcm.is_empty() {
            return;
        }
        if cod.hijo.is_none() {
            if cod.lanzado.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                return; // acaba de caerse: se espera antes de relanzarlo
            }
            cod.lanzado = Some(Instant::now());
            match self.abrir_mp3() {
                Ok(h) => cod.hijo = Some(h),
                Err(e) => return self.di(&format!("no arranca el codificador MP3 ({e})")),
            }
        }
        if let Some((hijo, entra)) = &mut cod.hijo
            && entra.write_all(pcm).and_then(|_| entra.flush()).is_err()
        {
            self.di("se cayo el codificador MP3; se relanza");
            let _ = hijo.kill();
            let _ = hijo.wait();
            cod.hijo = None;
        }
    }

    /// Manda el directo a un oyente hasta que se va (o no hay nada que mandarle).
    fn escuchar(&self, s: &mut TcpStream) -> io::Result<()> {
        self.oyentes.fetch_add(1, SeqCst);
        let mut pos = self.directo.entrada();
        let mut fin = Ok(());
        while fin.is_ok() {
            let Some(x) = self.directo.leer(&mut pos, SIN_EMISION) else { break };
            fin = s.write_all(&x);
        }
        self.oyentes.fetch_sub(1, SeqCst);
        fin
    }

    fn estado(&self) -> Value {
        let m = self.motor.estado();
        let ahora = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let hoy = Local::now()
            .date_naive()
            .and_time(NaiveTime::MIN)
            .and_local_timezone(Local)
            .earliest()
            .map_or(ahora - 86400.0, |d| d.timestamp() as f64);
        let mut bloques: Vec<(f64, f64)> =
            self.motor.memoria().bloques(hoy).unwrap_or_default().into_iter().map(|(a, b)| (a.max(hoy), b)).collect();
        let minutos = bloques.iter().map(|(a, b)| b - a).sum::<f64>() / 60.0;
        bloques.reverse();
        // round() de Python redondea la mitad al par
        let red = |x: f64| x.round_ties_even() as i64;
        json!({
            "clave": self.clave,
            "nombre": self.nombre,
            "conectado": self.conectado.load(SeqCst),
            "oyentes": self.oyentes.load(SeqCst),
            "retraso_s": red(m.retraso_s),
            "empieza_en_s": red(-m.pos_s).max(0),
            "musica_desde_s": m.mudo.then(|| red(m.pos_s - m.desde_s)),
            "minutos_hoy": red(minutos),
            "bloques_hoy": bloques,
            "minutos_conocidos": red(self.motor.memoria().len() as f64 * TROZO_S / 60.0),
            "ahora": ahora,
        })
    }
}

// ------------------------------------------------------------ web

/// Se abre antes de cargar los modelos, para fallar pronto si esta ocupado.
pub fn abrir_puerto(host: &str, puerto: u16) -> Res<TcpListener> {
    let abrir = || -> io::Result<TcpListener> {
        let mut dirs: Vec<_> = (host, puerto).to_socket_addrs()?.collect();
        dirs.sort_by_key(|d| !d.is_ipv4());
        TcpListener::bind(&dirs[..])
    };
    abrir().map_err(|e| format!("No se puede abrir {host}:{puerto} ({e})").into())
}

/// Sirve la pagina y los directos; no vuelve.
pub fn servir(oyente: TcpListener, host: &str, puerto: u16, emisoras: Vec<Arc<Emisora>>) -> Res<()> {
    let visible = if ["0.0.0.0", "127.0.0.1"].contains(&host) { "localhost" } else { host };
    println!("Listo: http://{visible}:{puerto}/");
    let emisoras = Arc::new(emisoras);
    for conexion in oyente.incoming() {
        match conexion {
            Ok(s) => {
                let e = emisoras.clone();
                // si no se puede crear el hilo, la conexion se cierra sin mas
                let _ = thread::Builder::new().spawn(move || atender(s, &e));
            }
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
    Ok(())
}

/// Quita los %XX (las claves pueden llevar tildes o enies).
fn descodificar(ruta: &str) -> String {
    let hex = |b: Option<&u8>| b.and_then(|&b| (b as char).to_digit(16));
    let (b, mut sale, mut i) = (ruta.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        match (b[i], hex(b.get(i + 1)), hex(b.get(i + 2))) {
            (b'%', Some(x), Some(y)) => {
                sale.push((x * 16 + y) as u8);
                i += 3;
            }
            (c, ..) => {
                sale.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&sale).into_owned()
}

fn responder(s: &mut TcpStream, estado: &str, tipo: &str, cuerpo: &[u8]) -> io::Result<()> {
    let n = cuerpo.len();
    write!(s, "HTTP/1.0 {estado}\r\nContent-Type: {tipo}\r\nContent-Length: {n}\r\nCache-Control: no-cache\r\n\r\n")?;
    s.write_all(cuerpo)
}

fn atender(mut s: TcpStream, emisoras: &[Arc<Emisora>]) -> io::Result<()> {
    s.set_read_timeout(Some(ESPERA_SOCKET))?;
    s.set_write_timeout(Some(ESPERA_SOCKET))?;
    // hay que leer la peticion entera: cerrar con datos sin leer corta la respuesta en Windows
    let (mut pet, mut x, inicio) = (Vec::new(), [0u8; 1024], Instant::now());
    while !pet.windows(4).any(|w| w == b"\r\n\r\n") && !pet.windows(2).any(|w| w == b"\n\n") {
        let n = s.read(&mut x)?;
        if n == 0 || pet.len() > 16 * 1024 || inicio.elapsed() > ESPERA_SOCKET {
            return Ok(());
        }
        pet.extend_from_slice(&x[..n]);
    }
    let pet = String::from_utf8_lossy(&pet);
    let mut partes = pet.lines().next().unwrap_or("").split_whitespace();
    let (metodo, camino) = (partes.next().unwrap_or(""), partes.next().unwrap_or(""));
    if metodo != "GET" {
        return responder(&mut s, "501 Not Implemented", "text/plain", b"solo GET\n");
    }
    let ruta = descodificar(camino.split('?').next().unwrap_or(""));
    let ruta = ruta.trim_matches('/');
    let (clave, resto) = ruta.split_once('/').unwrap_or((ruta, ""));
    let directo = emisoras.iter().find(|e| e.clave == clave && resto == "directo.mp3");
    match ruta {
        "" => responder(&mut s, "200 OK", "text/html; charset=utf-8", PAGINA.as_bytes()),
        "icono.svg" => responder(&mut s, "200 OK", "image/svg+xml", ICONO),
        "estado.json" => {
            let todas = Value::Array(emisoras.iter().map(|e| e.estado()).collect());
            responder(&mut s, "200 OK", "application/json", todas.to_string().as_bytes())
        }
        _ => match directo {
            Some(e) => {
                s.write_all(b"HTTP/1.0 200 OK\r\nContent-Type: audio/mpeg\r\nCache-Control: no-cache\r\n\r\n")?;
                e.escuchar(&mut s)
            }
            None => responder(&mut s, "404 Not Found", "text/plain", b"no encontrado\n"),
        },
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Tramas de mentira: cabecera y el numero de trama.
    fn tramas(desde: u32, n: u32) -> Vec<u8> {
        (desde..desde + n)
            .flat_map(|i| {
                let mut t = vec![0u8; TRAMA as usize];
                t[..2].copy_from_slice(&[0xff, 0xfb]);
                t[2..6].copy_from_slice(&i.to_le_bytes());
                t
            })
            .collect()
    }

    #[test]
    fn el_nuevo_empieza_10_s_atras_y_el_lento_salta_a_lo_mas_viejo() {
        let d = Directo::new();
        let mut nuevo = d.entrada();
        assert_eq!(nuevo, 0);
        assert!(d.leer(&mut nuevo, Duration::from_millis(10)).is_none());
        d.publicar(&tramas(0, 1000));
        let pos = d.entrada();
        assert_eq!(pos % TRAMA, 0);
        assert!((1000 * TRAMA - pos).abs_diff(ARRANQUE) < TRAMA);
        let mut lento = 0;
        d.publicar(&tramas(1000, 3000)); // mas de una vuelta al anillo
        let x = d.leer(&mut lento, Duration::from_millis(10)).unwrap();
        let primera = u64::from(u32::from_le_bytes(x[2..6].try_into().unwrap()));
        assert_eq!(x[..2], [0xff, 0xfb]);
        assert_eq!(primera, (4000 * TRAMA - ANILLO as u64).div_ceil(TRAMA));
        let mut recibido = x.len() as u64;
        while let Some(x) = d.leer(&mut lento, Duration::from_millis(10)) {
            recibido += x.len() as u64;
        }
        assert_eq!(recibido, (4000 - primera) * TRAMA);
    }

    #[test]
    fn descodifica_rutas() {
        assert_eq!(descodificar("/canci%C3%B3n/directo.mp3"), "/canción/directo.mp3");
        assert_eq!(descodificar("/a%2/%zz%"), "/a%2/%zz%");
    }

    #[test]
    fn solo_descarta_lo_repetido() {
        let ahora = Instant::now();
        let mut c = Corte { rafaga: 30.0, ultimo: None };
        assert_eq!(c.repetido(ahora), 0.0);
        c.ultimo = Some(ahora);
        assert_eq!(c.repetido(ahora + Duration::from_secs(5)), 25.0);
        assert_eq!(c.repetido(ahora + Duration::from_secs(40)), 0.0);
    }
}
