//! De audio a palabras con su hora (whisper.cpp). Usa la grafica si puede y, si no, la CPU.
//!
//! Las DLL oficiales de whisper.cpp se cargan al arrancar a traves de nativo/rb_whisper.c; aqui solo se declara su
//! interfaz. Los ajustes de la transcripcion (beam 1, temperatura 0, VAD, sin contexto anterior) estan en ese .c.
//!
//! La primera transcripcion con una grafica de la serie 50 compila los nucleos CUDA y tarda ~1 min; queda en la
//! cache del controlador (CUDA_CACHE_MAXSIZE lo pone `main`: la cache por defecto, 1 GB, se llena).
//! rb_whisper.c solo carga las DLL una vez por proceso (la primera carpeta que funcione).

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::marker::{PhantomData, PhantomPinned};
use std::sync::{Mutex, PoisonError};

use crate::nativo;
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

/// La carga de las DLL en el .c no admite dos hilos a la vez.
static CARGA: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dispositivo {
    Auto,
    Cpu,
    Cuda,
}

/// El puntero de C, que se cierra solo (tambien si `abrir` se queda a medias).
struct Modelo(*mut RbOido);

// SAFETY: el contexto de whisper.cpp no esta atado a un hilo; `Whisper::turno` impide usarlo desde dos a la vez.
unsafe impl Send for Modelo {}

impl Modelo {
    fn abrir(dir: &CStr, modelo: &CStr, gpu: bool) -> Res<Self> {
        let _carga = CARGA.lock().unwrap_or_else(PoisonError::into_inner);
        let mut err = [0 as c_char; 512];
        // SAFETY: cadenas terminadas en nulo y `err` con su tamano.
        let p = unsafe { rb_oido_abrir(dir.as_ptr(), modelo.as_ptr(), c_int::from(gpu), err.as_mut_ptr(), err.len()) };
        if p.is_null() {
            // SAFETY: snprintf siempre deja `err` terminado en nulo, y empieza a ceros.
            return Err(unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned().into());
        }
        Ok(Self(p))
    }

    fn dispositivo(&self) -> String {
        // SAFETY: devuelve una cadena que vive dentro del propio objeto.
        unsafe { CStr::from_ptr(rb_oido_dispositivo(self.0)) }.to_string_lossy().into_owned()
    }

    fn fichas(&mut self, pcm: &[f32], idioma: &CStr, vad: Option<&CStr>, hilos: i32) -> Res<Vec<Trozo>> {
        let n = c_int::try_from(pcm.len()).map_err(|_| "audio demasiado largo")?;
        let mut sale: Vec<Trozo> = Vec::new();
        // SAFETY: `pcm` tiene `n` muestras; `sale` vive mas que la llamada y solo la toca `recoger` mientras dura.
        let r = unsafe {
            rb_oido_fichas(
                self.0,
                pcm.as_ptr(),
                n,
                idioma.as_ptr(),
                vad.map_or(std::ptr::null(), CStr::as_ptr),
                hilos,
                recoger,
                (&raw mut sale).cast(),
            )
        };
        if r != 0 {
            return Err("whisper.cpp ha fallado al transcribir".into());
        }
        Ok(sale)
    }
}

impl Drop for Modelo {
    fn drop(&mut self) {
        // SAFETY: puntero de rb_oido_abrir, que se libera solo aqui.
        unsafe { rb_oido_cerrar(self.0) }
    }
}

/// Un trozo de palabra tal como lo da whisper.cpp.
type Trozo = (f64, f64, Vec<u8>);

unsafe extern "C" fn recoger(u: *mut c_void, t0: f64, t1: f64, bytes: *const c_char) {
    if bytes.is_null() {
        return;
    }
    // SAFETY: `u` es el `Vec<Trozo>` de `Modelo::fichas` y `bytes` termina en nulo; se copia enseguida.
    unsafe { (*u.cast::<Vec<Trozo>>()).push((t0, t1, CStr::from_ptr(bytes).to_bytes().to_vec())) }
}

/// Junta los trozos en palabras. `dur`: segundos del audio, para que ninguna hora se salga de el.
fn juntar(trozos: Vec<Trozo>, dur: f64) -> Vec<Palabra> {
    let mut juntos: Vec<Trozo> = Vec::new();
    for (t0, t1, b) in trozos {
        match juntos.last_mut() {
            Some(p) if b.first() != Some(&b' ') => {
                p.1 = p.1.max(t1);
                p.2.extend(b);
            }
            _ => juntos.push((t0, t1, b)),
        }
    }
    juntos
        .into_iter()
        .filter_map(|(ini, fin, b)| {
            // solo aqui, con la palabra entera, las letras partidas entre trozos vuelven a ser UTF-8
            let mut texto = String::from_utf8_lossy(&b).into_owned();
            if texto.trim().is_empty() {
                return None;
            }
            if !texto.starts_with(' ') {
                texto.insert(0, ' '); // el motor une las palabras sin separador
            }
            let ini = ini.clamp(0.0, dur);
            Some(Palabra { ini, fin: fin.clamp(ini, dur), texto })
        })
        .collect()
}

pub struct Whisper {
    /// Un solo modelo para todas las emisoras: se turnan.
    turno: Mutex<Modelo>,
    dispositivo: String,
    idioma: CString,
    vad: CString,
    hilos: i32,
}

impl Whisper {
    /// `modelo`: base, small, medium... (`nativo::modelo_voz`). `hilos`: 4 como en Python.
    pub fn abrir(modelo: &str, idioma: &str, dispositivo: Dispositivo, hilos: i32) -> Res<Self> {
        let modelo = CString::new(nativo::exigir(nativo::modelo_voz(modelo))?)?;
        let vad = CString::new(nativo::exigir(nativo::modelo_vad())?)?;
        let idioma = CString::new(idioma)?;
        // las DLL con CUDA sirven tambien sin grafica; las de CPU son las que hay si no se bajaron las otras
        let dll = if cfg!(windows) { "whisper.dll" } else { "libwhisper.so" };
        let hay = |cuda: bool| nativo::whisper(cuda).join(dll).exists();
        let probar = |gpu: bool| -> Res<(Modelo, String)> {
            if gpu && !hay(true) {
                return Err("faltan las DLL de CUDA".into());
            }
            let cuda = gpu || (!hay(false) && hay(true));
            let dir = CString::new(nativo::exigir(nativo::whisper(cuda))?)?;
            let mut m = Modelo::abrir(&dir, &modelo, gpu)?;
            let tarjeta = m.dispositivo();
            if gpu {
                if tarjeta == "cpu" {
                    return Err("whisper.cpp no ve ninguna grafica".into());
                }
                // sin VAD, que si no los ceros no llegan al modelo: aqui falla lo que no falla al cargar
                m.fichas(&[0.0; 16000], &idioma, None, hilos)?;
            }
            Ok((m, tarjeta))
        };
        let (m, tarjeta) = match dispositivo {
            Dispositivo::Cpu => probar(false)?,
            Dispositivo::Cuda => probar(true)?,
            Dispositivo::Auto => match probar(true) {
                Ok(x) => x,
                Err(e) => {
                    let e: String = e.to_string().chars().take(60).collect();
                    println!("sin grafica ({e}); se usa la CPU");
                    probar(false)?
                }
            },
        };
        Ok(Self { turno: Mutex::new(m), dispositivo: tarjeta, idioma, vad, hilos })
    }

    /// Grafica que se usa, o "cpu".
    pub fn dispositivo(&self) -> &str {
        &self.dispositivo
    }
}

impl Oido for Whisper {
    fn palabras(&self, pcm: &[f32]) -> Res<Vec<Palabra>> {
        let trozos = self.turno.lock().unwrap_or_else(PoisonError::into_inner).fichas(
            pcm,
            &self.idioma,
            Some(&self.vad),
            self.hilos,
        )?;
        Ok(juntar(trozos, pcm.len() as f64 / 16000.0))
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn t(a: f64, b: f64, x: &[u8]) -> Trozo {
        (a, b, x.to_vec())
    }

    #[test]
    fn juntar_letras_partidas_entre_fichas() {
        // " ¿Cuánto" con la ¿ y la á partidas por la mitad, y la puntuacion suelta
        let sale = juntar(
            vec![
                t(0.1, 0.2, b" \xc2"),
                t(0.2, 0.3, b"\xbfCu\xc3"),
                t(0.3, 0.5, b"\xa1nto"),
                t(0.5, 0.6, b"?"),
                t(0.7, 99.0, " añ".as_bytes()),
                t(99.0, 98.0, b"os"),
                t(2.0, 2.0, b" "),
            ],
            20.0,
        );
        let textos: Vec<&str> = sale.iter().map(|p| p.texto.as_str()).collect();
        assert_eq!(textos, [" ¿Cuánto?", " años"]);
        assert_eq!((sale[0].ini, sale[0].fin), (0.1, 0.6));
        assert_eq!((sale[1].ini, sale[1].fin), (0.7, 20.0));
    }

    #[test]
    fn juntar_sin_espacio_delante_y_bytes_rotos() {
        let sale = juntar(vec![t(0.0, 1.0, b"Hola"), t(1.0, 2.0, b" \xc3")], 5.0);
        assert_eq!(sale[0].texto, " Hola");
        assert_eq!(sale[1].texto, " \u{fffd}");
        assert!(juntar(Vec::new(), 5.0).is_empty());
    }

    /// Con los modelos de verdad (se salta si no estan): abre, transcribe silencio y ruido, y cierra.
    #[test]
    fn abre_y_oye_silencio() {
        if !nativo::modelo_voz("small").exists() || !nativo::whisper(false).join("whisper.dll").exists() {
            return;
        }
        let w = Whisper::abrir("small", "es", Dispositivo::Cpu, 4).unwrap();
        assert_eq!(w.dispositivo(), "cpu");
        assert!(w.palabras(&[0.0; 16000 * 15]).unwrap().is_empty()); // el VAD no deja pasar nada
        assert!(w.palabras(&[]).unwrap().is_empty());
        assert!(w.palabras(&[0.1; 100]).unwrap().is_empty());
    }
}
