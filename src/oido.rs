//! De audio a palabras con su hora (whisper.cpp). Usa la grafica si puede y, si no, la CPU.
//!
//! Las DLL oficiales de whisper.cpp se cargan al arrancar a traves de nativo/rb_whisper.c; aqui solo se declara su
//! interfaz. Los ajustes de la transcripcion (beam 1, temperatura 0, VAD, sin contexto anterior) estan en ese .c.
//!
//! La primera transcripcion con una grafica de la serie 50 compila los nucleos CUDA y tarda ~1 min; queda en la
//! cache del controlador (CUDA_CACHE_MAXSIZE lo pone `main`: la cache por defecto, 1 GB, se llena).
//! rb_whisper.c solo carga las DLL una vez por proceso (la primera carpeta que funcione).
//!
//! whisper.cpp vive en un hilo propio porque, si la grafica falla en marcha (controlador reiniciado, suspension...),
//! ggml no devuelve un error: aborta el programa entero. `averia` deja ese hilo parado para siempre en vez de abortar
//! y `Turno` sigue con otro en la CPU.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::marker::{PhantomData, PhantomPinned};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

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
    /// Carga las DLL (una vez). Devuelve 0 si va bien.
    fn rb_oido_libs(dir: *const c_char, averia: extern "C" fn(*const c_char), err: *mut c_char, nerr: usize) -> c_int;
    fn rb_oido_abrir(modelo: *const c_char, gpu: c_int, err: *mut c_char, nerr: usize) -> *mut RbOido;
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

/// Veces que ggml ha querido abortar.
static AVERIAS: AtomicUsize = AtomicUsize::new(0);

/// En lugar del abort() de ggml: avisa y no vuelve nunca, asi que el hilo que ha fallado se queda aqui.
extern "C" fn averia(mensaje: *const c_char) {
    if !mensaje.is_null() {
        // SAFETY: ggml pasa una cadena terminada en nulo.
        eprintln!("whisper.cpp: {}", unsafe { CStr::from_ptr(mensaje) }.to_string_lossy());
    }
    AVERIAS.fetch_add(1, SeqCst);
    loop {
        thread::park();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dispositivo {
    Auto,
    Cpu,
    Cuda,
}

/// El puntero de C, que se cierra solo. No sale del hilo que lo abre.
struct Modelo(*mut RbOido);

impl Modelo {
    fn abrir(dir: &CStr, modelo: &CStr, gpu: bool) -> Res<Self> {
        let mut err = [0 as c_char; 512];
        // SAFETY: snprintf siempre deja `err` terminado en nulo, y empieza a ceros.
        let fallo = |err: &[c_char]| unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned();
        {
            let _carga = CARGA.lock().unwrap_or_else(PoisonError::into_inner);
            // SAFETY: cadena terminada en nulo, `err` con su tamano y CARGA cogido.
            if unsafe { rb_oido_libs(dir.as_ptr(), averia, err.as_mut_ptr(), err.len()) } != 0 {
                return Err(fallo(&err).into());
            }
        }
        // SAFETY: cadena terminada en nulo y `err` con su tamano.
        let p = unsafe { rb_oido_abrir(modelo.as_ptr(), c_int::from(gpu), err.as_mut_ptr(), err.len()) };
        if p.is_null() {
            return Err(fallo(&err).into());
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

/// Oye un trozo de audio; solo se usa en el hilo que lo ha creado.
type Oye = Box<dyn FnMut(&[f32]) -> Res<Vec<Trozo>>>;
/// Abre un oido (dentro de su hilo) y dice en que dispositivo ha quedado.
type Abrir = Box<dyn FnOnce() -> Res<(String, Oye)> + Send>;

/// Lo que llegue por `r`, o nada si mientras tanto ggml ha abortado o el hilo se ha ido.
fn esperar<T>(r: &Receiver<T>, antes: usize) -> Option<T> {
    loop {
        match r.recv_timeout(Duration::from_millis(100)) {
            Ok(x) => return Some(x),
            Err(RecvTimeoutError::Timeout) if AVERIAS.load(SeqCst) == antes => {}
            Err(_) => return None,
        }
    }
}

/// El hilo que tiene el modelo.
struct Obrero {
    pide: Sender<Vec<f32>>,
    da: Receiver<Res<Vec<Trozo>>>,
}

impl Obrero {
    fn lanzar(abrir: Abrir) -> Res<(Self, String)> {
        let (pide, pedidos) = channel::<Vec<f32>>();
        let (responde, da) = channel();
        let (abierto, como) = channel();
        let antes = AVERIAS.load(SeqCst);
        thread::Builder::new().name("oido".into()).spawn(move || {
            let mut oye = match abrir() {
                Ok((tarjeta, oye)) => {
                    let _ = abierto.send(Ok(tarjeta));
                    oye
                }
                Err(e) => {
                    let _ = abierto.send(Err(e));
                    return;
                }
            };
            for pcm in pedidos {
                if responde.send(oye(&pcm)).is_err() {
                    break;
                }
            }
            drop(oye); // antes que `responde`: quien espera sabe asi que el modelo ya esta suelto
            drop(responde);
        })?;
        let tarjeta = esperar(&como, antes).ok_or("whisper.cpp se ha roto al abrirse")??;
        Ok((Self { pide, da }, tarjeta))
    }

    /// Nada: el hilo se ha roto y no va a volver a contestar.
    fn pedir(&self, pcm: &[f32]) -> Option<Res<Vec<Trozo>>> {
        let antes = AVERIAS.load(SeqCst);
        self.pide.send(pcm.to_vec()).ok()?;
        esperar(&self.da, antes)
    }

    /// Lo cierra y espera a que suelte el modelo (si al soltarlo ggml aborta, se queda ahi y no pasa nada).
    fn cerrar(self) {
        let antes = AVERIAS.load(SeqCst);
        drop(self.pide);
        let _ = esperar(&self.da, antes);
    }
}

struct Turno {
    obrero: Option<Obrero>,
    /// Como seguir en la CPU; solo lo hay mientras se usa la grafica.
    recambio: Option<Abrir>,
    /// Errores seguidos.
    fallos: u8,
}

impl Turno {
    /// Con la grafica rota (ggml aborta, o dos errores seguidos) pasa a la CPU y repite el trozo alli.
    fn trozos(&mut self, pcm: &[f32]) -> Res<Vec<Trozo>> {
        let obrero = self.obrero.as_ref().ok_or("whisper.cpp ya no responde")?;
        match obrero.pedir(pcm) {
            Some(Ok(x)) => {
                self.fallos = 0;
                return Ok(x);
            }
            Some(Err(e)) => {
                self.fallos = self.fallos.saturating_add(1);
                if self.fallos < 2 || self.recambio.is_none() {
                    return Err(e);
                }
                if let Some(o) = self.obrero.take() {
                    o.cerrar();
                }
            }
            None => self.obrero = None, // su hilo esta parado en `averia`: ni se cierra ni se espera
        }
        let abrir = self.recambio.take().ok_or("whisper.cpp se ha roto")?;
        println!("la grafica ha fallado; se sigue con la CPU");
        let (obrero, _) = Obrero::lanzar(abrir)?;
        self.fallos = 0;
        let sale = obrero.pedir(pcm);
        if sale.is_some() {
            self.obrero = Some(obrero);
        }
        sale.unwrap_or_else(|| Err("whisper.cpp se ha roto".into()))
    }
}

pub struct Whisper {
    /// Un solo modelo para todas las emisoras: se turnan.
    turno: Mutex<Turno>,
    dispositivo: String,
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
        let abridor = |gpu: bool| -> Res<Abrir> {
            if gpu && !hay(true) {
                return Err("faltan las DLL de CUDA".into());
            }
            let cuda = gpu || (!hay(false) && hay(true));
            let dir = CString::new(nativo::exigir(nativo::whisper(cuda))?)?;
            let (modelo, vad, idioma) = (modelo.clone(), vad.clone(), idioma.clone());
            Ok(Box::new(move || {
                let mut m = Modelo::abrir(&dir, &modelo, gpu)?;
                let tarjeta = m.dispositivo();
                if gpu {
                    if tarjeta == "cpu" {
                        return Err("whisper.cpp no ve ninguna grafica".into());
                    }
                    // sin VAD, que si no los ceros no llegan al modelo: aqui falla lo que no falla al cargar
                    m.fichas(&[0.0; 16000], &idioma, None, hilos)?;
                }
                let oye: Oye = Box::new(move |pcm| m.fichas(pcm, &idioma, Some(&vad), hilos));
                Ok((tarjeta, oye))
            }))
        };
        let probar = |gpu: bool| -> Res<(Turno, String)> {
            let (obrero, tarjeta) = Obrero::lanzar(abridor(gpu)?)?;
            let recambio = if gpu { Some(abridor(false)?) } else { None };
            Ok((Turno { obrero: Some(obrero), recambio, fallos: 0 }, tarjeta))
        };
        let (turno, tarjeta) = match dispositivo {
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
        Ok(Self { turno: Mutex::new(turno), dispositivo: tarjeta })
    }

    /// Grafica con la que arranco, o "cpu".
    pub fn dispositivo(&self) -> &str {
        &self.dispositivo
    }
}

impl Oido for Whisper {
    fn palabras(&self, pcm: &[f32]) -> Res<Vec<Palabra>> {
        let trozos = self.turno.lock().unwrap_or_else(PoisonError::into_inner).trozos(pcm)?;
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

    /// `AVERIAS` es de todo el proceso: las pruebas con hilo de oido, de una en una.
    static UNA: Mutex<()> = Mutex::new(());

    /// Un abridor de mentira cuyo oido contesta `sale(n)` en la llamada n.
    fn falso(sale: fn(u32) -> Res<Vec<Trozo>>) -> Abrir {
        Box::new(move || {
            let mut n = 0;
            let oye: Oye = Box::new(move |_| {
                n += 1;
                sale(n)
            });
            Ok((String::new(), oye))
        })
    }

    fn turno(gpu: fn(u32) -> Res<Vec<Trozo>>) -> Turno {
        let (obrero, _) = Obrero::lanzar(falso(gpu)).unwrap();
        let cpu = falso(|_| Ok(vec![t(0.0, 1.0, b" cpu")]));
        Turno { obrero: Some(obrero), recambio: Some(cpu), fallos: 0 }
    }

    #[test]
    fn la_grafica_rota_pasa_a_la_cpu() {
        let _una = UNA.lock().unwrap_or_else(PoisonError::into_inner);
        let cpu = vec![t(0.0, 1.0, b" cpu")];
        // un error suelto no cambia nada; dos seguidos, a la CPU con el mismo trozo
        let mut a = turno(|n| if n == 2 { Ok(Vec::new()) } else { Err("mal".into()) });
        assert!(a.trozos(&[0.0]).is_err());
        assert!(a.trozos(&[0.0]).unwrap().is_empty());
        assert!(a.trozos(&[0.0]).is_err());
        assert_eq!(a.trozos(&[0.0]).unwrap(), cpu);
        // ggml aborta: a la CPU sin perder el trozo
        let mut b = turno(|_| {
            averia(c"averia de prueba".as_ptr());
            Ok(Vec::new())
        });
        assert_eq!(b.trozos(&[0.0]).unwrap(), cpu);
        assert_eq!(b.trozos(&[0.0]).unwrap(), cpu);
    }

    /// Con los modelos de verdad (se salta si no estan): abre, transcribe silencio y ruido, y cierra.
    #[test]
    fn abre_y_oye_silencio() {
        if !nativo::modelo_voz("small").exists() || !nativo::whisper(false).join("whisper.dll").exists() {
            return;
        }
        let _una = UNA.lock().unwrap_or_else(PoisonError::into_inner);
        let w = Whisper::abrir("small", "es", Dispositivo::Cpu, 4).unwrap();
        assert_eq!(w.dispositivo(), "cpu");
        assert!(w.palabras(&[0.0; 16000 * 15]).unwrap().is_empty()); // el VAD no deja pasar nada
        assert!(w.palabras(&[]).unwrap().is_empty());
        assert!(w.palabras(&[0.1; 100]).unwrap().is_empty());
    }
}
