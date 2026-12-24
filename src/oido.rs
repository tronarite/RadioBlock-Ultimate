//! De audio a palabras con su hora (whisper.cpp). Usa la grafica si puede y, si no, la CPU.
//!
//! Las DLL oficiales de whisper.cpp se cargan al arrancar a traves de nativo/rb_whisper.c (ya hecho y probado);
//! aqui solo se declara su interfaz. Los ajustes de la transcripcion (beam 1, temperatura 0, VAD, sin contexto
//! anterior) estan en ese .c.
//!
//! Para `abrir`, lo medido (RTX 5060, DLL CUDA 12.4):
//! - `Dispositivo::Auto`: usar `nativo::whisper(true)` si existe (sirve tambien sin grafica), si no la de CPU.
//! - La primera transcripcion con una grafica de la serie 50 compila los nucleos CUDA y tarda ~1 min; queda en
//!   la cache del controlador. Hacer al abrir una transcripcion de prueba (1 s de ceros, SIN VAD, que si no no
//!   llega al modelo). CUDA_CACHE_MAXSIZE ya lo pone `main` (la cache por defecto, 1 GB, se llena).
//! - rb_whisper.c solo carga las DLL una vez por proceso (la primera carpeta que se le pida).

use std::ffi::{c_char, c_int, c_void};
use std::marker::{PhantomData, PhantomPinned};
use std::sync::Mutex;

use crate::tipos::{Oido, Palabra, Res};

#[repr(C)]
struct RbOido {
    _d: [u8; 0],
    _m: PhantomData<(*mut u8, PhantomPinned)>,
}

/// `t0`, `t1` en segundos (ya devueltos al tiempo original si hay VAD). `bytes` es un trozo de palabra en UTF-8,
/// que puede partir una letra por la mitad: juntar los bytes de la palabra entera antes de convertir a texto.
/// Un trozo que empieza por ' ' abre palabra nueva; los demas (incluida la puntuacion) se pegan a la anterior.
type Ficha = unsafe extern "C" fn(u: *mut c_void, t0: f64, t1: f64, bytes: *const c_char);

unsafe extern "C" {
    fn rb_oido_abrir(
        dir: *const c_char,
        modelo: *const c_char,
        gpu: c_int,
        err: *mut c_char,
        nerr: usize,
    ) -> *mut RbOido;
    /// Nombre de la grafica, o "cpu".
    fn rb_oido_dispositivo(o: *const RbOido) -> *const c_char;
    /// `vad` puede ser nulo (sin VAD). Devuelve 0 si va bien.
    fn rb_oido_fichas(
        o: *mut RbOido,
        pcm: *const f32,
        n: c_int,
        idioma: *const c_char,
        vad: *const c_char,
        hilos: c_int,
        ficha: Ficha,
        u: *mut c_void,
    ) -> c_int;
    fn rb_oido_cerrar(o: *mut RbOido);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dispositivo {
    Auto,
    Cpu,
    Cuda,
}

pub struct Whisper {
    /// Un solo modelo para todas las emisoras. El puntero solo se usa con el cerrojo cogido.
    turno: Mutex<*mut RbOido>,
    dispositivo: String,
    idioma: String,
    hilos: i32,
}

// SAFETY: el contexto de whisper.cpp no esta atado a un hilo y `turno` impide usarlo desde dos a la vez.
unsafe impl Send for Whisper {}
unsafe impl Sync for Whisper {}

impl Whisper {
    /// `modelo`: base, small, medium... (`nativo::modelo_voz`). `hilos`: 4 como en Python.
    pub fn abrir(modelo: &str, idioma: &str, dispositivo: Dispositivo, hilos: i32) -> Res<Self> {
        todo!()
    }

    /// Grafica que se usa, o "cpu".
    pub fn dispositivo(&self) -> &str {
        &self.dispositivo
    }
}

impl Oido for Whisper {
    fn palabras(&self, pcm: &[f32]) -> Res<Vec<Palabra>> {
        todo!()
    }
}

impl Drop for Whisper {
    fn drop(&mut self) {
        todo!()
    }
}
