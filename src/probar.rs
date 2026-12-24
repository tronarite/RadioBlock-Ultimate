//! Pasa una grabacion por el motor de verdad, sin esperar al tiempo real, y dice que silencia.
//!
//!     radioblock probar audio.mp3 [--memoria m.db] [--salida sale.mp3] [--texto] [--pesos p.npz]
//!                       [--modelo small] [--dispositivo auto|cpu|cuda]
//!
//! Referencia: radioblock/probar.py (misma salida, para poder comparar). Motor con `Reloj::Audio(ahora)`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::clasificador::{E5, Pesos};
use crate::memoria::Memoria;
use crate::motor::{Ajustes, Motor, PASO_S, RETRASO_S, Reloj, SR};
use crate::oido::Whisper;
use crate::servidor::ffmpeg;
use crate::tipos::{Palabra, Res};

const USO: &str = "uso: radioblock probar audio [--memoria m.db] [--salida sale.mp3] [--texto] [--pesos p.npz] \
                   [--modelo small] [--dispositivo auto|cpu|cuda]";

/// `args`: lo que va detras de `probar`.
pub fn main(args: &[String]) -> Res<()> {
    let valores = ["--memoria", "--salida", "--pesos", "--modelo", "--dispositivo"];
    let (sueltos, op) = crate::opciones(args, &valores, &["--texto"])?;
    let [audio] = sueltos.as_slice() else { return Err(USO.into()) };
    let salida = op.get("--salida");
    if salida.is_some_and(|s| mismo_archivo(audio, s)) {
        return Err("--salida no puede ser el mismo archivo que la entrada".into());
    }
    let dispositivo = crate::dispositivo(op.get("--dispositivo"))?;
    let modelo = op.get("--modelo").map_or("small", String::as_str);
    let sr = SR.to_string();

    let mut lee = Command::new(ffmpeg()?)
        .args(["-v", "error", "-i", audio, "-ac", "2", "-ar", &sr, "-f", "s16le", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut llega = lee.stdout.take().ok_or("ffmpeg sin salida")?;
    // trozos de un segundo
    let mut leer = || -> Res<Vec<u8>> {
        let mut x = Vec::with_capacity(SR * 4);
        llega.by_ref().take(SR as u64 * 4).read_to_end(&mut x)?;
        Ok(x)
    };
    let mut x = leer()?;
    if x.is_empty() {
        lee.wait()?;
        return Err(format!("ffmpeg no ha sacado audio de {audio}").into());
    }
    let mut graba = match salida {
        Some(s) => Some(
            Command::new(ffmpeg()?)
                .args(["-v", "error", "-y", "-f", "s16le", "-ac", "2", "-ar", &sr, "-i", "-", "-b:a", "128k", s])
                .stdin(Stdio::piped())
                .spawn()?,
        ),
        None => None,
    };

    let mem = Arc::new(Memoria::abrir(op.get("--memoria").map_or(":memory:", String::as_str))?);
    let oido = Arc::new(Whisper::abrir(modelo, "es", dispositivo, 4)?);
    let pesos = match op.get("--pesos") {
        Some(p) => Pesos::leer(Path::new(p))?,
        None => Pesos::incluidos(),
    };
    let clas = Arc::new(E5::abrir(2, pesos)?);
    let ahora = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
    let m = Motor::new(oido, clas, mem, Ajustes { reloj: Reloj::Audio(ahora), ..Ajustes::default() });

    let (t0, cpu0) = (Instant::now(), cpu_s());
    // las palabras, por su hora (los bits de un f64 positivo ordenan igual que el numero)
    let mut palabras: BTreeMap<u64, Palabra> = BTreeMap::new();
    let mut notas: BTreeMap<u32, f64> = BTreeMap::new();
    let mut sobra = (RETRASO_S * SR as f64) as usize * 4;
    loop {
        let fin = x.is_empty();
        if !fin {
            m.entra(&x);
        }
        while m.analizar()? {
            palabras.extend(m.palabras_recientes().into_iter().map(|p| (p.ini.to_bits(), p)));
            notas.extend(m.notas());
        }
        let y = m.sacar(fin);
        if let Some(g) = graba.as_mut().and_then(|g| g.stdin.as_mut()) {
            g.write_all(&y[sobra.min(y.len())..])?; // sin el minuto de espera del principio
            sobra = sobra.saturating_sub(y.len());
        }
        if fin {
            break;
        }
        x = leer()?;
    }
    if let Some(mut g) = graba
        && !g.wait()?.success()
    {
        return Err("ffmpeg no ha podido escribir la salida".into());
    }
    if !lee.wait()?.success() {
        return Err(format!("ffmpeg ha fallado al leer {audio}").into());
    }

    let e = m.estado();
    let mut bloques = m.bloques();
    if e.mudo {
        bloques.push((e.desde_s, e.recibido_s)); // la grabacion acaba en mitad de un bloque
    }
    let mmss = |t: f64| format!("{:02}:{:02}", (t / 60.0).floor() as i64, (t % 60.0) as i64);
    if op.contains_key("--texto") {
        for k in (0..=notas.keys().next_back().copied().unwrap_or(0)).step_by(3) {
            let c = f64::from(k) * PASO_S;
            let dentro = bloques.iter().any(|&(i, f)| i <= c && c <= f);
            let texto: String = palabras
                .values()
                .filter(|p| (c - 7.5..c + 7.5).contains(&((p.ini + p.fin) / 2.0)))
                .map(|p| p.texto.as_str())
                .collect();
            let nota = notas.get(&k).copied().unwrap_or(0.0);
            println!("{} {} {nota:+.1} {}", mmss(c), if dentro { "#" } else { " " }, texto.trim());
        }
    }
    let callado: Vec<String> = bloques.iter().map(|&(i, f)| format!("{}-{}", mmss(i), mmss(f))).collect();
    println!("silenciado: {}", if callado.is_empty() { "nada".into() } else { callado.join(" ") });
    println!(
        "{:.0} s de audio en {:.0} s (CPU {:.0} s); {} trozos en memoria",
        e.recibido_s,
        t0.elapsed().as_secs_f64(),
        cpu_s() - cpu0,
        m.memoria().len()
    );
    Ok(())
}

fn mismo_archivo(a: &str, b: &str) -> bool {
    matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Segundos de CPU gastados por este proceso.
#[cfg(windows)]
fn cpu_s() -> f64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(p: isize, alta: *mut u64, baja: *mut u64, nucleo: *mut u64, usuario: *mut u64) -> i32;
    }
    let (mut alta, mut baja, mut nucleo, mut usuario) = (0, 0, 0, 0);
    // SAFETY: cuatro FILETIME (8 bytes cada uno) propios; el identificador del proceso actual siempre vale.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut alta, &mut baja, &mut nucleo, &mut usuario) };
    (nucleo + usuario) as f64 / 1e7 // en decimas de microsegundo
}

#[cfg(not(windows))]
fn cpu_s() -> f64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    let tras = stat.rsplit_once(')').map_or("", |x| x.1);
    tras.split_whitespace().skip(11).take(2).filter_map(|x| x.parse::<f64>().ok()).sum::<f64>() / 100.0
}
