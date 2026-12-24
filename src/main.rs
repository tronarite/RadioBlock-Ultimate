//! radioblock [emisora o URL ...]      (sin nada: ser)
//! radioblock probar audio.mp3 ...
//! radioblock entrenar CARPETA ...

// TEMPORAL mientras se rellena el esqueleto: quitar cuando no quede ningun todo!().
#![allow(dead_code, unused)]

mod clasificador;
mod entrenar;
mod huella;
mod memoria;
mod motor;
mod nativo;
mod oido;
mod probar;
mod servidor;
mod tipos;

use std::process::ExitCode;

use crate::tipos::Res;

/// Las emisoras conocidas: clave -> {nombre, url}.
const EMISORAS: &str = include_str!("../radioblock/emisoras.json");

/// `args`: las emisoras y las opciones --host 127.0.0.1, --puerto 8070, --datos datos, --modelo small,
/// --dispositivo auto|cpu|cuda. Una URL o un archivo tambien valen como emisora (ver radioblock/__main__.py).
/// Un solo `Whisper` y un solo `E5` (con 2 hilos) para todas.
fn emitir(args: &[String]) -> Res<()> {
    todo!()
}

fn main() -> ExitCode {
    // La cache de nucleos CUDA por defecto (1 GB) se llena y habria que recompilarlos (~1 min) al arrancar.
    if std::env::var_os("CUDA_CACHE_MAXSIZE").is_none() {
        // SAFETY: todavia no hay mas hilos.
        unsafe { std::env::set_var("CUDA_CACHE_MAXSIZE", "4294967296") };
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hecho = match args.first().map(String::as_str) {
        Some("probar") => probar::main(&args[1..]),
        Some("entrenar") => entrenar::main(&args[1..]),
        _ => emitir(&args),
    };
    match hecho {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
