//! El motor: entra audio de la radio y sale el mismo audio, con retraso, con musica suave en vez de anuncios.
//!
//!     audio -> palabras -> evidencia cada 5 s  \
//!                                               +-> decision por bloques -> musica
//!     audio -> huellas  -> memoria             /          |
//!                             ^---------- se aprende el bloque silenciado
//!
//! El tiempo se cuenta en segundos de emision recibida (muestra / SR). `analizar` y `sacar` van en hilos
//! distintos: si el analisis se retrasa, la radio suena tal cual (nunca se queda muda por un fallo nuestro).
//!
//! Cerrojos: `salida` se coge poco rato (copiar audio, leer o escribir el estado de emision) y **nunca** mientras
//! se llama al oido, al clasificador o se calculan huellas; lo del analisis va en `analisis`, que `entra` y
//! `sacar` no tocan. Ninguno de los dos hilos espera al otro mas que eso.
//!
//! `_mono` de Python es `scipy.signal.resample_poly(x, 1, 3)`: FIR de 61 coeficientes (corte 1/3, ventana Kaiser
//! beta 5), centrado, ceros fuera de los bordes y ceil(n/3) muestras de salida.
//!
//! Pruebas: un doble de `Oido` puede llevar la cuenta del audio visto sumando `pcm.len()` de cada llamada (el
//! `pcm` que recibe es justo el trozo nuevo).

use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::huella as h;
use crate::memoria::Memoria;
use crate::tipos::{Clasificador, Oido, Palabra, Res};

/// Salida estereo s16le; el analisis usa mono a SR/3.
pub const SR: usize = 48000;
pub const RETRASO_S: f64 = 60.0;
/// El analisis corta por la pausa mas silenciosa entre ambos.
pub const TROZO_MIN_S: f64 = 14.0;
pub const TROZO_MAX_S: f64 = 20.0;
/// Una decision cada 5 s...
pub const PASO_S: f64 = 5.0;
/// ...mirando 20 s de texto.
pub const VENTANA_S: f64 = 20.0;
/// Lo que cuesta cambiar de programa a anuncio o al reves.
pub const CAMBIO: f64 = 5.0;
pub const SESGO: f64 = 0.0;
pub const PESO_MEMORIA: f64 = 4.0;
/// Fusibles.
pub const BLOQUE_MAX_S: f64 = 8.0 * 60.0;
pub const HORA_MAX_S: f64 = 25.0 * 60.0;
pub const RAMPA_S: f64 = 0.4;

/// El principio del trozo analizado anterior que se repite delante, y la rejilla a la que se ajusta `ana`.
const PREVIO_MAX: usize = 5 * SR;
const REJILLA: usize = 3 * h::SALTO;
const TROZO_MAX: usize = (TROZO_MAX_S * SR as f64) as usize;

/// Camino mas probable (Viterbi de dos estados) para las evidencias `e`, viniendo del estado `desde`: apartarse
/// de el cuesta `cambio`, tambien en el primer paso.
pub fn decidir(e: &[f64], desde: bool, cambio: f64) -> Vec<bool> {
    let mut d = if desde { [-cambio, 0.0] } else { [0.0, -cambio] };
    let mut atras = Vec::with_capacity(e.len());
    for &x in e {
        let m = [[d[0], d[1] - cambio], [d[0] - cambio, d[1]]]; // [estado nuevo][estado anterior]
        let de = [usize::from(m[0][1] > m[0][0]), usize::from(m[1][1] > m[1][0])];
        atras.push(de);
        d = [m[0][de[0]] - x / 2.0, m[1][de[1]] + x / 2.0];
    }
    let mut s = vec![false; e.len()];
    let mut k = usize::from(d[1] > d[0]);
    for i in (0..e.len()).rev() {
        s[i] = k == 1;
        k = atras[i][k];
    }
    s
}

/// La sintonia: cuatro acordes suaves de piano electrico en bucle, estereo a SR y volumen medio 1.
pub fn musica(segundos_acorde: f64) -> Vec<[f32; 2]> {
    use std::f64::consts::PI;
    let n = (segundos_acorde * SR as f64) as usize;
    let mut sale = vec![[0f32; 2]; 4 * n];
    let ultimo = (2 * n).saturating_sub(1) as f64 / SR as f64;
    let acordes = [[48, 64, 67, 71, 74], [45, 60, 64, 67, 71], [41, 60, 64, 69, 72], [43, 59, 62, 65, 69]];
    for (i, notas) in acordes.iter().enumerate() {
        let [bajo, a, b, c, d] = *notas;
        let orden = [bajo, a, b, c, d, c, b, a];
        for (j, &nota) in orden.iter().enumerate() {
            let f = 440.0 * 2f64.powf((nota - 69) as f64 / 12.0);
            let (caida, peso) = if j == 0 { (0.9, 1.0) } else { (1.5, 0.55) };
            let pan = 0.5 + 0.22 * (j as f64 * 1.9).sin();
            let inicio = i * n + (j as f64 * n as f64 / orden.len() as f64) as usize;
            for s in 0..2 * n {
                let t = s as f64 / SR as f64;
                let env = (t / 0.03).min(1.0) * (-t * caida).exp();
                let mut y = env * ((2.0 * PI * f * t).sin() + 0.25 * (-3.0 * t).exp() * (4.0 * PI * f * t).sin());
                y *= ((ultimo - t) / 0.5).clamp(0.0, 1.0) * peso;
                let q = (s + inicio) % (4 * n);
                sale[q][0] = (sale[q][0] as f64 + y * (1.0 - pan)) as f32;
                sale[q][1] = (sale[q][1] as f64 + y * pan) as f32;
            }
        }
    }
    let energia: f64 = sale.iter().flatten().map(|&x| (x * x) as f64).sum();
    let rms = ((energia / (8 * n) as f64) as f32).sqrt();
    sale.iter_mut().flatten().for_each(|x| *x /= rms);
    sale
}

/// El FIR de `scipy.signal.resample_poly(x, 1, 3)`: `firwin(61, 1/3, window=("kaiser", 5.0))`.
fn filtro() -> [f64; 61] {
    fn i0(x: f64) -> f64 {
        let (mut suma, mut termino, mut k) = (1.0, 1.0, 0.0);
        while termino > suma * 1e-17 {
            k += 1.0;
            termino *= (x / (2.0 * k)) * (x / (2.0 * k));
            suma += termino;
        }
        suma
    }
    let mut c = [0.0; 61];
    for (i, v) in c.iter_mut().enumerate() {
        let m = i as f64 - 30.0;
        let a = std::f64::consts::PI * m / 3.0;
        let sinc = if m == 0.0 { 1.0 } else { a.sin() / a };
        *v = sinc / 3.0 * i0(5.0 * (1.0 - (m / 30.0) * (m / 30.0)).sqrt()) / i0(5.0);
    }
    let total: f64 = c.iter().sum();
    c.iter_mut().for_each(|v| *v /= total);
    c
}

/// De 48 a 16 kHz, igual que `resample_poly(x, 1, 3)`: centrado, ceros fuera de los bordes y ceil(n/3) muestras.
fn diezmar(x: &[f32]) -> Vec<f32> {
    let c = filtro().map(|v| v as f32);
    (0..x.len().div_ceil(3))
        .map(|m| {
            let centro = 3 * m;
            let a = centro.saturating_sub(30);
            let b = (centro + 31).min(x.len());
            x[a..b].iter().zip(&c[a + 30 - centro..]).fold(0.0, |s, (&v, &k)| s + v * k)
        })
        .collect()
}

/// Audio a SR estereo -> mono a 16 kHz en [-1, 1].
fn mono(x: &[[i16; 2]]) -> Vec<f32> {
    diezmar(&x.iter().map(|&[i, d]| (i as f32 + d as f32) / 2.0 / 32768.0).collect::<Vec<_>>())
}

/// Muestra (16 kHz) del punto mas silencioso entre dos segundos de x.
fn pausa(x: &[f32], desde_s: f64, hasta_s: f64, centro_s: Option<f64>) -> usize {
    const M: usize = 1600; // tramos de 0,1 s; se mira la media de 0,3
    let a = (desde_s * h::SR as f64).max(0.0) as usize;
    let b = ((hasta_s * h::SR as f64).max(0.0) as usize).min(x.len());
    let k = b.saturating_sub(a) / M;
    if k < 3 {
        return a;
    }
    let db: Vec<f64> = x[a..a + k * M]
        .as_chunks::<M>()
        .0
        .iter()
        .map(|tramo| {
            let media = (tramo.iter().map(|&v| (v * v) as f64).sum::<f64>() / M as f64) as f32;
            (10.0 * (media + 1e-9).log10()) as f64
        })
        .collect();
    let (mut mejor, mut minimo) = (0, f64::INFINITY);
    for (j, v) in db.windows(3).enumerate() {
        let tercio = 1.0 / 3.0;
        let mut v = v[0] * tercio + v[1] * tercio + v[2] * tercio;
        if let Some(c) = centro_s {
            v += 1.5 * ((a as f64 + (j as f64 + 1.5) * M as f64) / h::SR as f64 - c).abs();
        }
        if v < minimo {
            (mejor, minimo) = (j, v);
        }
    }
    a + mejor * M + M * 3 / 2
}

/// `x // y` de Python con y > 0.
fn piso(x: f64, y: f64) -> i64 {
    let resto = x % y;
    let d = (x - resto) / y;
    if resto < 0.0 { (d - 1.0).round() as i64 } else { d.round() as i64 }
}

/// De donde sale la hora (segundos Unix) con la que se apunta lo aprendido.
pub enum Reloj {
    Sistema,
    /// Para archivos: hora inicial + segundos de audio recibidos.
    Audio(f64),
}

pub struct Ajustes {
    pub retraso_s: f64,
    /// `None`: la de `musica(4.0)`.
    pub musica: Option<Vec<[f32; 2]>>,
    pub reloj: Reloj,
}

impl Default for Ajustes {
    fn default() -> Self {
        Self { retraso_s: RETRASO_S, musica: None, reloj: Reloj::Sistema }
    }
}

/// Foto del motor para la pagina y para probar.
#[derive(Clone, Copy, Debug)]
pub struct EstadoMotor {
    pub retraso_s: f64,
    /// Lo siguiente que sale; negativo mientras se llena el retraso.
    pub pos_s: f64,
    pub mudo: bool,
    /// Principio del bloque en curso (solo vale si `mudo`).
    pub desde_s: f64,
    pub recibido_s: f64,
    /// Veces que el equipo no ha dado abasto.
    pub saltos: u64,
}

pub struct Motor {
    oido: Arc<dyn Oido>,
    clas: Arc<dyn Clasificador>,
    mem: Arc<Memoria>,
    reloj: Reloj,
    retraso: usize, // muestras
    sintonia: Vec<[f32; 2]>,
    n: AtomicU64,   // muestras recibidas
    ana: AtomicU64, // analizado hasta aqui
    saltos: AtomicU64,
    salida: Mutex<Salida>,
    analisis: Mutex<Analisis>,
}

/// El audio pendiente y lo que se esta emitiendo.
struct Salida {
    buf: VecDeque<[i16; 2]>,
    base: usize,                    // muestra del principio de buf
    pos: i64,                       // lo siguiente que sale
    cambios: VecDeque<(f64, bool)>, // decisiones por aplicar, en orden
    quiere: bool,                   // lo decidido: esto es un bloque de anuncios
    mudo: bool,                     // lo que suena: `quiere`, salvo que haya saltado un fusible
    desde: f64,
    fusible: bool,              // ha saltado: suena la radio hasta que acabe el bloque decidido
    retenidos: Vec<(f64, f64)>, // los tramos en que ha pasado eso (el que sigue abierto acaba en infinito)
    vol: f64,
    gan: f64,
    i_mus: usize,
    bloques: Vec<(f64, f64)>,        // bloques ya emitidos
    pend: Vec<(f64, f64)>,           // los que faltan por aprender
    recientes: VecDeque<(f64, f64)>, // como mucho 400
}

impl Salida {
    /// Las muestras [a, b) que haya en el bufer.
    fn copiar(&self, a: usize, b: usize) -> Vec<[i16; 2]> {
        let b = b.saturating_sub(self.base).min(self.buf.len());
        let a = a.saturating_sub(self.base).min(b);
        self.buf.range(a..b).copied().collect()
    }

    /// `ahora`: hora a la que se emitio lo que esta saliendo. El bloque que se cierra se deja en `anotar`.
    fn cambiar(&mut self, mudo: bool, t: f64, ahora: f64, anotar: &mut Vec<(f64, f64)>) {
        if mudo == self.mudo {
            return;
        }
        self.mudo = mudo;
        if mudo {
            self.desde = t;
            return;
        }
        if self.recientes.len() == 400 {
            self.recientes.pop_front();
        }
        self.recientes.push_back((self.desde, t));
        self.bloques.push((self.desde, t));
        if !self.fusible {
            self.pend.push((self.desde, t));
        }
        anotar.push((ahora - (t - self.desde), ahora));
    }

    /// Salta si el bloque en curso, o la musica de la ultima hora, se pasa. Hasta que no acabe lo decidido no se
    /// vuelve a silenciar.
    fn vigilar_fusibles(&mut self, t: f64) {
        if !self.quiere || self.fusible {
            return;
        }
        let antes: f64 = self.recientes.iter().filter(|x| x.1 > t - 3600.0).map(|&(a, b)| b - a.max(t - 3600.0)).sum();
        let este = if self.mudo { t - self.desde } else { 0.0 };
        if este > BLOQUE_MAX_S || antes + este > HORA_MAX_S {
            self.fusible = true;
            self.retenidos.push((t, f64::INFINITY));
        }
    }

    /// El bloque decidido se ha acabado: el fusible, si habia saltado, deja de retener la radio.
    fn soltar_fusible(&mut self, t: f64) {
        if std::mem::take(&mut self.fusible)
            && let Some(r) = self.retenidos.last_mut()
        {
            r.1 = t;
        }
    }
}

/// Solo lo usa el hilo que analiza (y las consultas de `probar`).
#[derive(Default)]
struct Analisis {
    pal: Vec<Palabra>,               // palabras recientes, horas absolutas
    texto: BTreeMap<u32, f64>,       // paso -> evidencia del texto
    vistos: Vec<(i64, f64, bool)>,   // (id, inicio_s, votado) de trozos reconocidos
    hist: Vec<(Vec<u32>, Vec<i32>)>, // huellas recientes con trama absoluta
}

impl Motor {
    pub fn new(oido: Arc<dyn Oido>, clas: Arc<dyn Clasificador>, mem: Arc<Memoria>, ajustes: Ajustes) -> Self {
        let retraso = (ajustes.retraso_s * SR as f64) as usize;
        Self {
            oido,
            clas,
            mem,
            reloj: ajustes.reloj,
            retraso,
            sintonia: ajustes.musica.unwrap_or_else(|| musica(4.0)),
            n: AtomicU64::new(0),
            ana: AtomicU64::new(0),
            saltos: AtomicU64::new(0),
            salida: Mutex::new(Salida {
                buf: VecDeque::new(),
                base: 0,
                pos: -(retraso as i64),
                cambios: VecDeque::new(),
                quiere: false,
                mudo: false,
                desde: 0.0,
                fusible: false,
                retenidos: Vec::new(),
                vol: 1500.0,
                gan: 0.0,
                i_mus: 0,
                bloques: Vec::new(),
                pend: Vec::new(),
                recientes: VecDeque::new(),
            }),
            analisis: Mutex::default(),
        }
    }

    // un panic en un hilo no puede dejar el motor inservible para los demas
    fn salida(&self) -> MutexGuard<'_, Salida> {
        self.salida.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn analisis(&self) -> MutexGuard<'_, Analisis> {
        self.analisis.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hora(&self) -> f64 {
        match self.reloj {
            Reloj::Sistema => SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()),
            Reloj::Audio(t0) => t0 + self.n.load(SeqCst) as f64 / SR as f64,
        }
    }

    // ------------------------------------------------------------ audio
    /// PCM s16le estereo a SR, en cualquier cantidad (tramas enteras).
    pub fn entra(&self, pcm: &[u8]) {
        let tramas = pcm.as_chunks::<4>().0;
        let mut s = self.salida();
        s.buf.extend(tramas.iter().map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])]));
        self.n.fetch_add(tramas.len() as u64, SeqCst);
    }

    // ------------------------------------------------------------ analisis
    /// Analiza el siguiente trozo si ya ha llegado. Devuelve si ha hecho algo.
    ///
    /// Si algo falla (error o panic) se salta lo atrasado y vuelve la radio, ademas de devolver el error.
    pub fn analizar(&self) -> Res<bool> {
        if self.atraso() < TROZO_MAX {
            return Ok(false);
        }
        let fallo = match catch_unwind(AssertUnwindSafe(|| self.analizar_trozo())) {
            Ok(Ok(())) => return Ok(true),
            Ok(Err(e)) => e,
            Err(p) => {
                let que = p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str));
                format!("panic al analizar: {}", que.unwrap_or("?")).into()
            }
        };
        self.saltar();
        Err(fallo)
    }

    /// Muestras recibidas y sin analizar.
    fn atraso(&self) -> usize {
        self.n.load(SeqCst).saturating_sub(self.ana.load(SeqCst)) as usize
    }

    fn analizar_trozo(&self) -> Res<()> {
        let mut an = self.analisis();
        if self.atraso() > self.retraso {
            // vamos tarde: se salta y suena la radio tal cual
            self.saltar();
            self.saltos.fetch_add(1, SeqCst);
        }
        self.aprender(&mut an)?;
        let a = self.ana.load(SeqCst) as usize;
        let (previo, crudo) = {
            let s = self.salida();
            let previo = a.saturating_sub(s.base).min(PREVIO_MAX) / REJILLA * REJILLA;
            (previo, s.copiar(a - previo, a + TROZO_MAX))
        };
        let x = mono(&crudo);
        let q = previo / 3;
        let corte = (q + pausa(&x[q..], TROZO_MIN_S, TROZO_MAX_S, None)) / h::SALTO * h::SALTO;
        let x = &x[..corte];
        let hasta = a + (corte - q) * 3;
        let (ini, fin) = (a as f64 / SR as f64, hasta as f64 / SR as f64);

        // primero lo que puede fallar; el estado no se toca hasta tenerlo todo
        let mut pal = an.pal.clone();
        let nuevas = self.oido.palabras(&x[q..])?;
        pal.extend(nuevas.into_iter().map(|p| Palabra { ini: ini + p.ini, fin: ini + p.fin, texto: p.texto }));
        let (ks, notas) = self.evidencia(&pal, ini, fin)?;

        an.pal = pal;
        self.reconocer(&mut an, x, a - previo, q);
        an.texto.extend(ks.into_iter().zip(notas));
        let viejo = fin - 15.0 * 60.0;
        an.pal.retain(|p| p.fin > fin - 2.0 * VENTANA_S);
        an.texto.retain(|&k, _| k as f64 * PASO_S > viejo);
        an.vistos.retain(|v| v.1 > viejo);
        an.hist.retain(|(_, f)| f.last().is_some_and(|&f| f as f64 * h::FRAME_S > viejo));
        self.ana.fetch_max(hasta as u64, SeqCst);
        self.decidir_bloques(&an, fin);
        Ok(())
    }

    /// Deja sin analizar lo atrasado: sonara la radio tal cual. Para cuando `analizar` falla.
    pub fn saltar(&self) {
        let destino = self.n.load(SeqCst).saturating_sub(TROZO_MAX as u64) / REJILLA as u64 * REJILLA as u64;
        self.ana.fetch_max(destino, SeqCst);
        // y si estaba sonando la musica, vuelve la radio: nadie va a decidir cuando acaba ese bloque
        self.salida().cambios = VecDeque::from([(0.0, false)]);
    }

    fn reconocer(&self, an: &mut Analisis, x: &[f32], muestra0: usize, q: usize) {
        let (hashes, tramas) = h::huella(x);
        let f0 = (muestra0 / REJILLA) as i32;
        for (id, trama) in self.mem.buscar(&hashes, &tramas) {
            let t = (f0 + trama) as f64 * h::FRAME_S;
            if !an.vistos.iter().any(|v| v.0 == id && (v.1 - t).abs() < 2.0) {
                an.vistos.push((id, t, false));
            }
        }
        let desde = (q / h::SALTO) as i32;
        an.hist.push(hashes.into_iter().zip(tramas).filter(|x| x.1 >= desde).map(|(h, f)| (h, f + f0)).unzip());
    }

    /// Pasos a los que afecta el trozo [ini, fin] y su nota.
    fn evidencia(&self, pal: &[Palabra], ini: f64, fin: f64) -> Res<(Vec<u32>, Vec<f64>)> {
        let k0 = piso(ini - VENTANA_S / 2.0, PASO_S).max(0);
        let ks: Vec<u32> = (k0..=piso(fin - 4.0, PASO_S)).map(|k| k as u32).collect();
        let textos: Vec<String> = ks
            .iter()
            .map(|&k| {
                let cerca = |p: &&Palabra| ((p.ini + p.fin) / 2.0 - k as f64 * PASO_S).abs() <= VENTANA_S / 2.0;
                pal.iter().filter(cerca).map(|p| p.texto.as_str()).collect::<String>().trim().to_string()
            })
            .collect();
        let notas = self.clas.evidencia(&textos)?;
        Ok((ks, notas))
    }

    fn recuerdo(&self, an: &Analisis, k: u32) -> f64 {
        let (a, b) = ((k as f64 - 0.5) * PASO_S, (k as f64 + 0.5) * PASO_S);
        let s: f64 =
            an.vistos.iter().map(|&(id, t, _)| (b.min(t + PASO_S) - a.max(t)).max(0.0) * self.mem.valor(id)).sum();
        PESO_MEMORIA * (s / PASO_S).clamp(-1.0, 1.0)
    }

    fn decidir_bloques(&self, an: &Analisis, fin: f64) {
        let (pos, quiere) = {
            let s = self.salida();
            (s.pos as f64 / SR as f64, s.quiere)
        };
        let k0 = (pos / PASO_S).ceil().max(0.0) as u32;
        let Some(&k1) = an.texto.keys().next_back().filter(|&&k1| k1 >= k0) else { return };
        let e: Vec<f64> = (k0..=k1)
            .map(|k| (an.texto.get(&k).copied().unwrap_or(0.0) + SESGO + self.recuerdo(an, k)).clamp(-4.0, 4.0))
            .collect();
        let mut cambios = VecDeque::new();
        let mut antes = quiere;
        for (k, v) in (k0..).zip(decidir(&e, quiere, CAMBIO)) {
            if v != antes {
                cambios.push_back((self.borde((k as f64 - 0.5) * PASO_S, fin), v));
                antes = v;
            }
        }
        self.publicar(cambios, quiere);
    }

    /// Deja las decisiones para `sacar`. `quiere_visto`: lo decidido en la salida cuando se tomaron.
    fn publicar(&self, mut cambios: VecDeque<(f64, bool)>, quiere_visto: bool) {
        let mut s = self.salida();
        // mientras se decidia, `sacar` ha puesto la musica con la lista vieja: los cambios de la nueva parten de
        // la radio, asi que se vuelve a ella (si no, una lista vacia dejaria la musica puesta)
        if s.quiere && !quiere_visto {
            cambios.push_front((0.0, false));
        }
        s.cambios = cambios;
    }

    /// Lleva un cambio a la pausa cercana mas silenciosa, para no cortar palabras.
    fn borde(&self, t: f64, fin: f64) -> f64 {
        let (a, b, i, crudo) = {
            let s = self.salida();
            let a = (s.base as f64 / SR as f64).max(s.pos as f64 / SR as f64).max(t - 3.5);
            let b = fin.min(t + 3.5);
            if b - a < 1.0 {
                return t;
            }
            let i = (a * SR as f64) as usize;
            (a, b, i, s.copiar(i, (b * SR as f64) as usize))
        };
        i as f64 / SR as f64 + pausa(&mono(&crudo), 0.0, b - a, Some(t - a)) as f64 / h::SR as f64
    }

    // ------------------------------------------------------------ aprendizaje
    /// Con los bloques ya emitidos: votan los trozos reconocidos y se guarda lo que no se conocia.
    fn aprender(&self, an: &mut Analisis) -> Res<()> {
        let ahora = self.hora();
        self.mem.olvidar(ahora)?;
        // todo de una vez: un bloque que se cierre despues de mirar tambien empieza despues de `pos`
        let (pend, pos, anuncios) = {
            let mut s = self.salida();
            let pos = s.pos as f64 / SR as f64;
            s.retenidos.retain(|r| r.1 > pos - 3600.0);
            let mut anuncios: Vec<(f64, f64)> = s.recientes.iter().chain(&s.retenidos).copied().collect();
            if s.mudo {
                anuncios.push((s.desde, f64::INFINITY));
            }
            (std::mem::take(&mut s.pend), pos, anuncios)
        };
        let mut nuevos = Vec::new();
        for (a, b) in pend {
            let v: Vec<f64> = an
                .texto
                .iter()
                .filter(|&(&k, _)| a <= k as f64 * PASO_S && k as f64 * PASO_S <= b)
                .map(|(_, &x)| x)
                .collect();
            // el texto manda: la memoria no se da la razon a si misma
            let anuncio = !v.is_empty() && v.iter().sum::<f64>() / v.len() as f64 > 0.0;
            let mut dentro = Vec::new();
            for x in an.vistos.iter_mut().filter(|x| a - 2.0 <= x.1 && x.1 + PASO_S <= b + 2.0) {
                if !x.2 {
                    self.mem.votar(x.0, anuncio, ahora)?;
                    x.2 = true;
                }
                dentro.push(x.1);
            }
            if !anuncio || an.hist.is_empty() {
                continue;
            }
            let mut inicios: Vec<f64> = (0..piso(b - a, PASO_S)).map(|i| a + i as f64 * PASO_S).collect();
            if inicios.last().is_some_and(|&u| b - (u + PASO_S) > 1.0) {
                inicios.push(b - PASO_S);
            }
            for t in inicios {
                let conocido: f64 = dentro.iter().map(|&u| (t.min(u) + PASO_S - t.max(u)).max(0.0)).sum();
                if conocido >= PASO_S / 2.0 {
                    continue;
                }
                let f0 = (t / h::FRAME_S) as i32;
                let hasta = f0 as f64 + PASO_S / h::FRAME_S;
                nuevos.push(
                    an.hist
                        .iter()
                        .flat_map(|(h, f)| h.iter().zip(f))
                        .filter(|&(_, &f)| f >= f0 && (f as f64) < hasta)
                        .map(|(&h, &f)| (h, f - f0))
                        .unzip(),
                );
            }
        }
        if !nuevos.is_empty() {
            self.mem.aprender(&nuevos, ahora)?;
        }
        // reconocido y del todo fuera de lo silenciado (o que se tenia que silenciar): voto en contra
        for x in &mut an.vistos {
            let (a, b) = (x.1, x.1 + PASO_S);
            if !x.2 && b + 5.0 < pos && !anuncios.iter().any(|&(i, f)| i < b && a < f) {
                self.mem.votar(x.0, false, ahora)?;
                x.2 = true;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ salida
    /// Audio que ya puede sonar (s16le estereo). `todo` lo vacia sin esperar al retraso (pruebas con archivos).
    pub fn sacar(&self, todo: bool) -> Vec<u8> {
        const M: usize = SR / 10;
        let espera = if todo { 0 } else { self.retraso as i64 };
        let paso = 0.1 / RAMPA_S;
        let (mut sale, mut anotar) = (Vec::new(), Vec::new());
        let mut y = vec![[0f32; 2]; M];
        let mut guarda = self.salida();
        let s = &mut *guarda;
        let n = (s.base + s.buf.len()) as i64;
        let analizado = self.ana.load(SeqCst) as i64;
        while s.pos + M as i64 + espera <= n {
            let t = s.pos as f64 / SR as f64;
            while let Some(&(cuando, v)) = s.cambios.front() {
                if cuando > t + RAMPA_S / 2.0 {
                    break;
                }
                s.quiere = v;
                s.cambios.pop_front();
            }
            // el analisis se ha atascado (colgado, sin fallar): de aqui en adelante nadie ha decidido nada
            if !todo && s.pos + M as i64 > analizado {
                s.quiere = false;
                s.cambios.clear();
            }
            if !s.quiere {
                s.soltar_fusible(t);
            }
            if s.pos >= 0 {
                let ahora = self.hora() - self.retraso as f64 / SR as f64; // hora de emision de lo que sale
                s.vigilar_fusibles(t);
                s.cambiar(s.quiere && !s.fusible, t, ahora, &mut anotar);
            }
            let meta = if s.mudo || s.pos < 0 { 0.0 } else { 1.0 };
            let g1 = s.gan + (meta - s.gan).clamp(-paso, paso);
            y.fill([0.0; 2]);
            if s.pos + M as i64 > 0 {
                let a = (s.pos.max(0) as usize).saturating_sub(s.base);
                let b = ((s.pos + M as i64) as usize - s.base).min(s.buf.len());
                let hay = b.saturating_sub(a);
                for (y, x) in y[M - hay..].iter_mut().zip(s.buf.range(a..a + hay)) {
                    *y = [x[0] as f32, x[1] as f32];
                }
                if s.gan == 1.0 && g1 == 1.0 {
                    let energia: f64 = y[M - hay..].iter().flatten().map(|&v| (v * v) as f64).sum();
                    let r = ((energia / (2 * hay) as f64) as f32).sqrt() as f64;
                    if r > 100.0 {
                        s.vol += 0.02 * (r - s.vol);
                    }
                }
            }
            if s.gan < 1.0 || g1 < 1.0 {
                let fuerza = (s.vol * 0.4).min(2500.0) as f32;
                let tramo = (g1 - s.gan) / (M - 1) as f64;
                for (i, y) in y.iter_mut().enumerate() {
                    let g = if i == M - 1 { g1 } else { s.gan + i as f64 * tramo } as f32;
                    let m = self.sintonia[(s.i_mus + i) % self.sintonia.len()];
                    *y = [y[0] * g + m[0] * (1.0 - g) * fuerza, y[1] * g + m[1] * (1.0 - g) * fuerza];
                }
                s.i_mus += M;
            } else {
                s.i_mus = 0;
            }
            s.gan = g1;
            s.pos += M as i64;
            sale.extend(y.iter().flatten().flat_map(|&v| (v.clamp(-32768.0, 32767.0) as i16).to_le_bytes()));
        }
        // lo que se ha quedado mas de un retraso sin analizar ya no se analizara: se saltara
        let limite = s.pos.min(analizado.max(n - self.retraso as i64)) - 6 * SR as i64;
        let sobra = (limite - s.base as i64).clamp(0, s.buf.len() as i64) as usize;
        s.buf.drain(..sobra);
        s.base += sobra;
        drop(guarda);
        // fuera del cerrojo: la base puede estar ocupada aprendiendo
        for (ini, fin) in anotar {
            if let Err(e) = self.mem.anotar_bloque(ini, fin) {
                eprintln!("no se ha podido anotar el bloque: {e}");
            }
        }
        sale
    }

    pub fn estado(&self) -> EstadoMotor {
        let s = self.salida();
        EstadoMotor {
            retraso_s: self.retraso as f64 / SR as f64,
            pos_s: s.pos as f64 / SR as f64,
            mudo: s.mudo,
            desde_s: s.desde,
            recibido_s: self.n.load(SeqCst) as f64 / SR as f64,
            saltos: self.saltos.load(SeqCst),
        }
    }

    pub fn mudo(&self) -> bool {
        self.salida().mudo
    }

    /// Bloques ya emitidos (sin el que este en curso).
    pub fn bloques(&self) -> Vec<(f64, f64)> {
        self.salida().bloques.clone()
    }

    /// Palabras de los ultimos ~40 s analizados, con horas de emision.
    pub fn palabras_recientes(&self) -> Vec<Palabra> {
        self.analisis().pal.clone()
    }

    /// Evidencia del texto por paso (paso k = segundo k * PASO_S), de los ultimos 15 min.
    pub fn notas(&self) -> BTreeMap<u32, f64> {
        self.analisis().texto.clone()
    }

    pub fn memoria(&self) -> &Arc<Memoria> {
        &self.mem
    }
}

#[cfg(test)]
mod pruebas {
    //! Las del motor (audio sintetico y sin modelos), las del reparto entre hilos y las que
    //! comparan con los vectores de la version Python (datos/base/golden; sin ellos se saltan).
    use std::collections::HashSet;
    use std::f64::consts::TAU;
    use std::path::PathBuf;
    use std::sync::LazyLock;
    use std::sync::atomic::{AtomicU8, AtomicUsize};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    static SINT: LazyLock<Vec<[f32; 2]>> = LazyLock::new(|| musica(4.0));
    const BIEN: u8 = 0;
    const ERROR: u8 = 1;
    const PANIC: u8 = 2;

    /// `numpy.random.default_rng(semilla).uniform` (SeedSequence + PCG64): asi el audio sintetico es el mismo
    /// que el de las medidas de la version Python.
    struct Azar {
        estado: u128,
        inc: u128,
    }

    impl Azar {
        const POR: u128 = 0x2360_ED05_1FC6_5DA4_4385_DF64_9FCC_F645;

        fn new(semilla: u32) -> Self {
            fn mezcla(mut v: u32, k: &mut u32, por: u32) -> u32 {
                v ^= *k;
                *k = k.wrapping_mul(por);
                v = v.wrapping_mul(*k);
                v ^ (v >> 16)
            }
            let mut k = 0x43b0_d7e5;
            let mut pozo = [semilla, 0, 0, 0].map(|v| mezcla(v, &mut k, 0x931e_8875));
            for de in 0..4 {
                for a in (0..4).filter(|&a| a != de) {
                    let h = mezcla(pozo[de], &mut k, 0x931e_8875);
                    let r = pozo[a].wrapping_mul(0xca01_f9dd).wrapping_sub(h.wrapping_mul(0x4973_f715));
                    pozo[a] = r ^ (r >> 16);
                }
            }
            let mut k = 0x8b51_f9dd;
            let p: [u128; 8] = std::array::from_fn(|i| mezcla(pozo[i % 4], &mut k, 0x58f3_8ded) as u128);
            let par = |i: usize| p[i] | p[i + 1] << 32;
            let inc = (par(4) << 64 | par(6)) << 1 | 1;
            let estado = inc.wrapping_add(par(0) << 64 | par(2)).wrapping_mul(Self::POR).wrapping_add(inc);
            Self { estado, inc }
        }

        fn uniforme(&mut self, a: f64, b: f64) -> f64 {
            self.estado = self.estado.wrapping_mul(Self::POR).wrapping_add(self.inc);
            let x = ((self.estado >> 64) as u64 ^ self.estado as u64).rotate_right((self.estado >> 122) as u32);
            a + (b - a) * ((x >> 11) as f64 / (1u64 << 53) as f64)
        }
    }

    /// Tonos al azar que cambian cada 0,1 s: con picos claros, como la voz o la musica.
    fn sonido(segundos: f64, semilla: u32) -> Vec<[i16; 2]> {
        let mut azar = Azar::new(semilla);
        let mut sale = Vec::new();
        for _ in 0..(segundos * 10.0) as usize {
            let f: [f64; 5] = std::array::from_fn(|_| azar.uniforme(200.0, 4500.0));
            let p: [f64; 5] = std::array::from_fn(|_| azar.uniforme(0.0, 6.0));
            sale.extend((0..SR / 10).map(|i| {
                let t = i as f64 / SR as f64;
                let v: f64 = f.iter().zip(p).map(|(&f, p)| (TAU * f * t + p).sin()).sum();
                let v = (v * 1500.0) as i16;
                [v, v]
            }));
        }
        sale
    }

    fn bytes(x: &[[i16; 2]]) -> Vec<u8> {
        x.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn muestras(x: &[u8]) -> Vec<[i16; 2]> {
        x.as_chunks::<4>()
            .0
            .iter()
            .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
            .collect()
    }

    /// Hace de oido y de clasificador: `anuncios` son los tramos (s) que el texto delata.
    #[derive(Default)]
    struct Guion {
        anuncios: Vec<(f64, f64)>,
        visto: AtomicUsize, // muestras a 16 kHz ya oidas
        oido: AtomicU8,
        clas: AtomicU8,
    }

    fn fallar(modo: &AtomicU8) -> Res<()> {
        match modo.load(SeqCst) {
            ERROR => Err("fallo de prueba".into()),
            PANIC => panic!("panic de prueba"),
            _ => Ok(()),
        }
    }

    impl Oido for Guion {
        fn palabras(&self, pcm: &[f32]) -> Res<Vec<Palabra>> {
            fallar(&self.oido)?;
            let t0 = self.visto.fetch_add(pcm.len(), SeqCst) as f64 / h::SR as f64;
            Ok((0..20)
                .map(|d| Palabra { ini: d as f64, fin: d as f64 + 0.5, texto: format!(" {}", t0 + d as f64) })
                .collect())
        }
    }

    impl Clasificador for Guion {
        fn evidencia(&self, textos: &[String]) -> Res<Vec<f64>> {
            fallar(&self.clas)?;
            Ok(textos
                .iter()
                .map(|t| {
                    let v: Vec<f64> = t.split_whitespace().map(|x| x.parse().unwrap()).collect();
                    let c = if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 };
                    if self.anuncios.iter().any(|&(a, b)| a <= c && c < b) { 3.0 } else { -1.5 }
                })
                .collect())
        }
    }

    fn memoria() -> Arc<Memoria> {
        Arc::new(Memoria::abrir(":memory:").unwrap())
    }

    fn motor(guion: &Arc<Guion>, mem: Arc<Memoria>) -> Motor {
        let ajustes = Ajustes { musica: Some(SINT.clone()), reloj: Reloj::Audio(1e9), ..Default::default() };
        Motor::new(guion.clone(), guion.clone(), mem, ajustes)
    }

    fn guion(anuncios: &[(f64, f64)]) -> Arc<Guion> {
        Arc::new(Guion { anuncios: anuncios.to_vec(), ..Default::default() })
    }

    /// Pasa el audio por el motor y devuelve lo que sale, sin el minuto de espera del principio.
    fn pasar(audio: &[[i16; 2]], anuncios: &[(f64, f64)], mem: Arc<Memoria>) -> (Motor, Vec<[i16; 2]>) {
        let m = motor(&guion(anuncios), mem);
        let mut sale = Vec::new();
        for trozo in audio.chunks(SR) {
            m.entra(&bytes(trozo));
            while m.analizar().unwrap() {}
            sale.extend(m.sacar(false));
        }
        sale.extend(m.sacar(true));
        let mut sale = muestras(&sale);
        sale.drain(..m.retraso);
        (m, sale)
    }

    #[test]
    fn decidir_ignora_un_despiste() {
        let e = [-2., -2., 3., -2., -2., 3., 3., -1., 3., 3., -2., -2., -2.];
        let s: String = decidir(&e, false, CAMBIO).iter().map(|&v| if v { '1' } else { '0' }).collect();
        assert_eq!(s, "0000011111000");
    }

    /// Contra todos los caminos posibles: cada cambio cuesta, tambien el primero (venir de `desde`).
    #[test]
    fn decidir_cobra_el_cambio_desde_el_primer_paso() {
        // 4 puntos de texto no compensan un cambio de 5; venia de programa o de anuncio
        assert_eq!(decidir(&[4.0], false, CAMBIO), [false]);
        assert_eq!(decidir(&[-4.0], true, CAMBIO), [true]);
        let mut azar = Azar::new(3);
        for caso in 0..300 {
            let n = 1 + caso % 8;
            let e: Vec<f64> = (0..n).map(|_| azar.uniforme(-4.0, 4.0)).collect();
            let desde = caso % 2 == 0;
            let nota = |s: &[bool]| {
                let cambios = s.iter().zip([desde].iter().chain(s)).filter(|(a, b)| a != b).count();
                let texto: f64 = e.iter().zip(s).map(|(&x, &v)| if v { x / 2.0 } else { -x / 2.0 }).sum();
                texto - CAMBIO * cambios as f64
            };
            let mejor = (0..1u32 << n)
                .map(|bits| nota(&(0..n).map(|i| bits >> i & 1 == 1).collect::<Vec<_>>()))
                .fold(f64::NEG_INFINITY, f64::max);
            assert!((nota(&decidir(&e, desde, CAMBIO)) - mejor).abs() < 1e-9, "caso {caso}");
        }
    }

    #[test]
    fn silencia_aprende_y_reconoce() {
        let anuncio = sonido(60.0, 1);
        let audio = [sonido(100.0, 2), anuncio.clone(), sonido(200.0, 3), anuncio, sonido(100.0, 4)].concat();
        let (m, sale) = pasar(&audio, &[(100.0, 160.0)], memoria()); // la segunda vez el texto no lo delata
        let bloques = m.bloques();
        assert_eq!(bloques.len(), 2, "{bloques:?}");
        for (&(a, b), (x, y)) in bloques.iter().zip([(100.0, 160.0), (360.0, 420.0)]) {
            assert!((a - x).abs() + (b - y).abs() < 10.0, "{bloques:?}");
        }
        let igual = |a: usize, b: usize| sale[a * SR..b * SR] == audio[a * SR..b * SR];
        assert!(igual(5, 90) && igual(170, 350) && igual(430, 500), "el programa sale intacto");
        assert!(!igual(110, 150));
        let suma: f64 = sale[110 * SR..150 * SR].iter().flatten().map(|&v| (v as f64).abs()).sum();
        assert!(suma / (80 * SR) as f64 > 50.0, "suena musica, no silencio");
        assert_eq!(m.memoria().bloques(0.0).unwrap().len(), 2);
    }

    #[test]
    fn olvida_lo_que_no_era_anuncio() {
        let sintonia = sonido(30.0, 5);
        let mem = memoria();
        let audio = [sonido(60.0, 6), sintonia.clone(), sonido(150.0, 7)].concat();
        pasar(&audio, &[(60.0, 90.0)], mem.clone());
        assert!(mem.len() > 0);
        for i in 0..4 {
            let audio = [sonido(60.0, 10 + i), sintonia.clone(), sonido(150.0, 20 + i)].concat();
            pasar(&audio, &[], mem.clone());
        }
        assert!(mem.len() <= 1, "{}", mem.len()); // puede quedar un trozo del borde, que no se repite
    }

    #[test]
    fn fusible() {
        let audio = sonido(900.0, 8);
        let (m, sale) = pasar(&audio, &[(0.0, 900.0)], memoria());
        let b = m.bloques();
        assert!(b.len() == 1 && b[0].1 - b[0].0 < BLOQUE_MAX_S + 5.0, "{b:?}");
        // y la radio se queda: no vuelve la musica mientras siga ese bloque
        assert!(!m.mudo() && sale[500 * SR..890 * SR] == audio[500 * SR..890 * SR]);
    }

    /// Aplica unas decisiones sobre `segundos` de silencio, sin analisis, y devuelve los bloques emitidos.
    fn emitir(cambios: &[(f64, bool)], segundos: usize) -> Vec<(i64, i64)> {
        let m = motor(&guion(&[]), memoria());
        m.salida().cambios = cambios.iter().copied().collect();
        let segundo = vec![0u8; SR * 4];
        for _ in 0..segundos {
            m.entra(&segundo);
            m.sacar(true);
        }
        m.bloques().iter().map(|&(a, b)| (a.round() as i64, b.round() as i64)).collect()
    }

    #[test]
    fn el_tope_por_hora_retiene_la_radio() {
        let cambios: Vec<(f64, bool)> = [100, 600, 1100, 1600]
            .iter()
            .flat_map(|&a| [(a as f64, true), (a as f64 + 400.0, false)])
            .chain([(2100.0, true), (2160.0, false)])
            .collect();
        // a los 25 minutos de musica se corta el cuarto bloque, y el quinto ni empieza
        assert_eq!(emitir(&cambios, 2200), [(100, 500), (600, 1000), (1100, 1500), (1600, 1900)]);
        // pasada la hora, se vuelve a silenciar
        let despues: Vec<(f64, bool)> = cambios.iter().copied().chain([(4500.0, true), (4560.0, false)]).collect();
        assert_eq!(emitir(&despues, 4600).last(), Some(&(4500, 4560)));
    }

    /// El analisis no falla: se queda colgado en mitad de un bloque.
    #[test]
    fn si_el_analisis_se_cuelga_vuelve_la_radio_y_el_bufer_no_crece() {
        let audio = sonido(300.0, 13);
        let m = motor(&guion(&[(0.0, 1e9)]), memoria());
        let (mut sale, mut colgado) = (Vec::new(), false);
        for trozo in audio.chunks(SR) {
            m.entra(&bytes(trozo));
            colgado |= m.mudo();
            while !colgado && m.analizar().unwrap() {}
            sale.extend(m.sacar(false));
        }
        assert!(colgado && !m.mudo());
        // lo analizado se acaba como mucho un retraso despues de colgarse; desde los 150 s suena la radio
        let sale = muestras(&sale);
        assert!(sale[m.retraso + 150 * SR..] == audio[150 * SR..sale.len() - m.retraso]);
        assert!(m.salida().buf.len() <= m.retraso + 7 * SR, "{}", m.salida().buf.len() / SR);
    }

    #[test]
    fn solo_vota_en_contra_lo_que_no_toca_ningun_bloque() {
        let m = motor(&guion(&[]), memoria());
        let trozo = |base: u32| ((base..base + 80).collect(), (0..80).collect());
        let trozos: Vec<(Vec<u32>, Vec<i32>)> = (0..6).map(|i| trozo(i * 1000)).collect();
        m.memoria().aprender(&trozos, 1e9).unwrap();
        {
            let mut s = m.salida();
            s.pos = 1000 * SR as i64;
            s.recientes.push_back((100.0, 130.0)); // emitido
            s.retenidos.push((300.0, 700.0)); // el fusible retuvo la radio
            (s.mudo, s.desde) = (true, 800.0); // en curso
        }
        let mut an = m.analisis();
        // a medias por delante y por detras, dentro del fusible, a medias del que esta en curso, y dos fuera
        an.vistos = [97.0, 128.0, 500.0, 797.0, 50.0, 200.0]
            .iter()
            .enumerate()
            .map(|(i, &t)| (i as i64 + 1, t, false))
            .collect();
        m.aprender(&mut an).unwrap();
        let en_contra: Vec<i64> = (1..=6).filter(|&id| m.memoria().valor(id) < 1.0).collect();
        assert_eq!(en_contra, [5, 6]);
    }

    #[test]
    fn si_el_analisis_se_atasca_suena_la_radio() {
        let audio = sonido(150.0, 9);
        let m = motor(&guion(&[(0.0, 150.0)]), memoria());
        m.entra(&bytes(&audio));
        let sale = muestras(&m.sacar(false));
        let sale = &sale[m.retraso..];
        assert!(sale.len() > SR && sale[SR..] == audio[SR..sale.len()]);
    }

    /// El analisis se rompe (error o panic, del oido o del clasificador) en mitad de un bloque.
    #[test]
    fn si_el_analisis_falla_en_mitad_de_un_bloque_vuelve_la_radio() {
        let audio = sonido(230.0, 11);
        for (modo, en_oido) in [(ERROR, true), (PANIC, true), (ERROR, false), (PANIC, false)] {
            let g = guion(&[(0.0, 1e9)]);
            let m = motor(&g, memoria());
            let (mut sale, mut fallos, mut vuelve) = (Vec::new(), 0, None);
            for trozo in audio.chunks(SR) {
                m.entra(&bytes(trozo));
                if m.mudo() && vuelve.is_none() {
                    if en_oido { &g.oido } else { &g.clas }.store(modo, SeqCst);
                }
                loop {
                    match m.analizar() {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(_) => {
                            fallos += 1;
                            vuelve.get_or_insert(sale.len() / 4 + SR); // un segundo para la rampa
                            break;
                        }
                    }
                }
                sale.extend(m.sacar(false));
            }
            assert!(fallos > 1, "{modo} {en_oido}");
            assert!(!m.mudo());
            let sale = muestras(&sale);
            let desde = vuelve.unwrap();
            assert!(sale[desde..] == audio[desde - m.retraso..sale.len() - m.retraso], "{modo} {en_oido}");
            // y cuando el analisis se recupera, sigue funcionando
            g.oido.store(BIEN, SeqCst);
            g.clas.store(BIEN, SeqCst);
            for _ in 0..100 {
                m.entra(&bytes(&audio[..SR]));
                while m.analizar().unwrap() {}
                m.sacar(false);
            }
            assert!(m.mudo());
        }
    }

    #[test]
    fn saltar_descarta_lo_decidido() {
        let m = motor(&guion(&[]), memoria());
        m.salida().quiere = true;
        m.salida().cambios = VecDeque::from([(100.0, false), (130.0, true)]);
        m.saltar();
        assert_eq!(m.salida().cambios, [(0.0, false)]);
    }

    #[test]
    fn una_decision_tomada_con_la_salida_vieja_no_deja_la_musica_puesta() {
        let m = motor(&guion(&[]), memoria());
        m.salida().quiere = true; // `sacar` la ha puesto despues de mirar
        m.publicar(VecDeque::new(), false);
        assert_eq!(m.salida().cambios, [(0.0, false)]);
        m.publicar(VecDeque::new(), true);
        assert!(m.salida().cambios.is_empty());
    }

    /// Un oido que se queda dentro hasta que la prueba le deja seguir.
    struct Tapon {
        dentro: mpsc::Sender<()>,
        seguir: Mutex<mpsc::Receiver<()>>,
    }

    impl Tapon {
        fn esperar(&self) -> Res<()> {
            self.dentro.send(())?;
            Ok(self.seguir.lock().unwrap().recv_timeout(Duration::from_secs(10))?)
        }
    }

    impl Oido for Tapon {
        fn palabras(&self, _pcm: &[f32]) -> Res<Vec<Palabra>> {
            self.esperar()?;
            Ok(Vec::new())
        }
    }

    impl Clasificador for Tapon {
        fn evidencia(&self, textos: &[String]) -> Res<Vec<f64>> {
            self.esperar()?;
            Ok(vec![-1.5; textos.len()])
        }
    }

    #[test]
    fn la_radio_no_espera_al_oido_ni_al_clasificador() {
        let (dentro, entrado) = mpsc::channel();
        let (seguir, sigue) = mpsc::channel();
        let tapon = Arc::new(Tapon { dentro, seguir: Mutex::new(sigue) });
        let ajustes = Ajustes { musica: Some(SINT.clone()), ..Default::default() };
        let m = Motor::new(tapon.clone(), tapon, memoria(), ajustes);
        let audio = bytes(&sonido(30.0, 12));
        m.entra(&audio);
        std::thread::scope(|hilos| {
            let analisis = hilos.spawn(|| m.analizar());
            for _ in 0..2 {
                entrado.recv_timeout(Duration::from_secs(10)).unwrap();
                m.entra(&audio);
                assert!(!m.sacar(false).is_empty());
                assert!(!m.estado().mudo && m.bloques().is_empty());
                seguir.send(()).unwrap();
            }
            assert!(analisis.join().unwrap().unwrap());
        });
    }

    // ------------------------------------------------------------ frente a Python
    fn oro() -> Option<PathBuf> {
        let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("datos/base/golden");
        if !d.is_dir() {
            eprintln!("sin {}: no se compara con Python", d.display());
            return None;
        }
        Some(d)
    }

    fn leer<const N: usize, T>(d: &std::path::Path, nombre: &str, de: fn([u8; N]) -> T) -> Vec<T> {
        let x = std::fs::read(d.join(nombre)).unwrap_or_else(|e| panic!("{nombre}: {e}"));
        x.as_chunks::<N>().0.iter().map(|&c| de(c)).collect()
    }

    fn f32s(d: &std::path::Path, nombre: &str) -> Vec<f32> {
        leer(d, nombre, f32::from_le_bytes)
    }

    fn cerca(a: &[f32], b: &[f32], tolerancia: f32, que: &str) {
        assert_eq!(a.len(), b.len(), "{que}");
        let max = a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        assert!(max <= tolerancia, "{que}: difiere hasta {max}");
    }

    struct Lector<'a>(&'a [u8]);

    impl Lector<'_> {
        fn toma<const N: usize>(&mut self) -> [u8; N] {
            let (a, b) = self.0.split_first_chunk::<N>().unwrap();
            self.0 = b;
            *a
        }
    }

    #[test]
    fn oro_decidir() {
        let Some(d) = oro() else { return };
        let datos = std::fs::read(d.join("decidir.bin")).unwrap();
        let mut l = Lector(&datos);
        // Python no cobraba el cambio en el primer paso. Donde su camino sale de `desde` no habia nada que cobrar
        // y tiene que seguir siendo el mejor; los demas casos los cubre la prueba contra todos los caminos.
        let mut comparados = 0;
        for caso in 0..u32::from_le_bytes(l.toma()) {
            let n = u32::from_le_bytes(l.toma()) as usize;
            let desde = l.toma::<1>()[0] != 0;
            let cambio = f64::from_le_bytes(l.toma());
            let e: Vec<f64> = (0..n).map(|_| f64::from_le_bytes(l.toma())).collect();
            let sale: Vec<bool> = (0..n).map(|_| l.toma::<1>()[0] != 0).collect();
            if sale.first() == Some(&desde) {
                assert_eq!(decidir(&e, desde, cambio), sale, "caso {caso}");
                comparados += 1;
            }
        }
        assert!(l.0.is_empty());
        assert!(comparados > 0);
    }

    #[test]
    fn oro_pausa() {
        let Some(d) = oro() else { return };
        let datos = std::fs::read(d.join("pausa.bin")).unwrap();
        let mut l = Lector(&datos);
        for caso in 0..u32::from_le_bytes(l.toma()) {
            let n = u32::from_le_bytes(l.toma()) as usize;
            let [desde, hasta, centro]: [f64; 3] = std::array::from_fn(|_| f64::from_le_bytes(l.toma()));
            let x: Vec<f32> = (0..n).map(|_| f32::from_le_bytes(l.toma())).collect();
            let sale = i64::from_le_bytes(l.toma()) as usize;
            assert_eq!(pausa(&x, desde, hasta, (!centro.is_nan()).then_some(centro)), sale, "caso {caso}");
        }
        assert!(l.0.is_empty());
    }

    #[test]
    fn oro_musica() {
        let Some(d) = oro() else { return };
        for (seg, nombre) in [(4.0, "musica_4.f32"), (0.25, "musica_0.25.f32")] {
            cerca(musica(seg).as_flattened(), &f32s(&d, nombre), 1e-5, nombre);
        }
    }

    #[test]
    fn oro_remuestreo() {
        let Some(d) = oro() else { return };
        for (a, b) in filtro().iter().zip(leer(&d, "resample_filtro.f64", f64::from_le_bytes)) {
            assert!((a - b).abs() < 1e-14, "{a} {b}");
        }
        for n in [1, 2, 3, 4, 31, 61, 1000, 48000] {
            let x = f32s(&d, &format!("resample_{n}.in.f32"));
            cerca(&diezmar(&x), &f32s(&d, &format!("resample_{n}.out.f32")), 1e-6, &format!("resample {n}"));
        }
        let crudo = leer(&d, "mono.in.i16", i16::from_le_bytes);
        cerca(&mono(crudo.as_chunks::<2>().0), &f32s(&d, "mono.out.f32"), 1e-6, "mono");
    }

    #[test]
    fn oro_huella() {
        let Some(d) = oro() else { return };
        for caso in ["programa", "anuncio", "cola", "ruido", "silencio", "corto", "justo"] {
            let x = f32s(&d, &format!("huella_{caso}.in.f32"));
            let h_py = leer(&d, &format!("huella_{caso}.hash.u32"), u32::from_le_bytes);
            let f_py = leer(&d, &format!("huella_{caso}.frame.i32"), i32::from_le_bytes);
            let (hashes, tramas) = h::huella(&x);
            let nuestra: HashSet<(u32, i32)> = hashes.iter().copied().zip(tramas.iter().copied()).collect();
            let suya: HashSet<(u32, i32)> = h_py.iter().copied().zip(f_py.iter().copied()).collect();
            let comunes = nuestra.intersection(&suya).count();
            eprintln!("huella {caso}: {} pares (Python {}), comunes {comunes}", hashes.len(), h_py.len());
            assert_eq!(hashes.len(), h_py.len(), "{caso}");
            assert_eq!(nuestra, suya, "{caso}");
            assert!(hashes == h_py && tramas == f_py, "{caso}: mismo conjunto en otro orden");
        }
    }

    #[test]
    fn oro_buscar() {
        let Some(d) = oro() else { return };
        let mem = memoria();
        let trozos: Vec<(Vec<u32>, Vec<i32>)> = (1..=3)
            .map(|i| {
                let f = leer(&d, &format!("buscar_trozo{i}.frame.u16"), u16::from_le_bytes);
                (
                    leer(&d, &format!("buscar_trozo{i}.hash.u32"), u32::from_le_bytes),
                    f.into_iter().map(i32::from).collect(),
                )
            })
            .collect();
        assert_eq!(mem.aprender(&trozos, 0.0).unwrap(), 3);
        for q in ["mismo", "desplazado", "otro"] {
            let hashes = leer(&d, &format!("buscar_{q}.hash.u32"), u32::from_le_bytes);
            let tramas = leer(&d, &format!("buscar_{q}.frame.i32"), i32::from_le_bytes);
            let mut nuestra: Vec<i32> = Vec::new();
            let mut halla = mem.buscar(&hashes, &tramas);
            halla.sort();
            nuestra.extend(halla.iter().flat_map(|&(id, f)| [id as i32, f]));
            assert_eq!(nuestra, leer(&d, &format!("buscar_{q}.sale.i32"), i32::from_le_bytes), "{q}");
        }
    }
}
