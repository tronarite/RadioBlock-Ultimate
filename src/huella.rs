//! Huella acustica (tipo Shazam): reconoce un audio que ya ha sonado, este donde este dentro de la ventana.
//!
//! Solo coincide el mismo audio (el mismo anuncio grabado), no uno parecido.
//! Da las mismas huellas que la version Python (np.hanning simetrica; maximum_filter de scipy con borde "reflect").

use std::sync::{Arc, LazyLock};

use realfft::{RealFftPlanner, RealToComplex};

pub const SR: usize = 16000;
pub const N_FFT: usize = 1024;
pub const SALTO: usize = 256;
/// 16 ms por trama.
pub const FRAME_S: f64 = SALTO as f64 / SR as f64;
/// 125 Hz - 5,1 kHz: lo que sobrevive a cualquier codec de radio.
pub const BINS: std::ops::Range<usize> = 8..330;
/// Un pico es el maximo de +-7 bins y +-10 tramas.
pub const VECINOS: (usize, usize) = (15, 21);
pub const PAREJAS: usize = 6;
pub const DT_MAX: usize = 127;

static FFT: LazyLock<Arc<dyn RealToComplex<f32>>> = LazyLock::new(|| RealFftPlanner::new().plan_fft_forward(N_FFT));
static VENTANA: LazyLock<Vec<f32>> = LazyLock::new(|| {
    (0..N_FFT).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (N_FFT - 1) as f64).cos()) as f32).collect()
});

/// PCM mono a 16 kHz -> (hashes, trama de cada hash), sin orden particular. Las dos listas miden lo mismo.
pub fn huella(pcm: &[f32]) -> (Vec<u32>, Vec<i32>) {
    let (mut hashes, mut tramas) = (Vec::new(), Vec::new());
    if pcm.len() < N_FFT * 4 {
        return (hashes, tramas);
    }
    let (nt, nb) = ((pcm.len() - N_FFT) / SALTO + 1, BINS.len());

    // espectrograma logaritmico, trama a trama: esp[t * nb + bin]
    let mut esp = vec![0f32; nt * nb];
    let (mut entra, mut sale, mut aparte) = (FFT.make_input_vec(), FFT.make_output_vec(), FFT.make_scratch_vec());
    for (t, fila) in esp.chunks_exact_mut(nb).enumerate() {
        for ((e, &x), &v) in entra.iter_mut().zip(&pcm[t * SALTO..]).zip(VENTANA.iter()) {
            *e = x * v;
        }
        FFT.process_with_scratch(&mut entra, &mut sale, &mut aparte).expect("tamanos fijos");
        for (y, c) in fila.iter_mut().zip(&sale[BINS]) {
            *y = (c.norm() + 1e-3).ln();
        }
    }

    // maximo en la vecindad, primero por bins y luego por tramas. Recortar la ventana en los bordes da lo mismo
    // que "reflect" (lo reflejado ya esta dentro de la ventana).
    let (rb, rt) = (VECINOS.0 / 2, VECINOS.1 / 2);
    let mut por_bin = vec![0f32; nt * nb];
    for (fila, max) in esp.chunks_exact(nb).zip(por_bin.chunks_exact_mut(nb)) {
        for (b, m) in max.iter_mut().enumerate() {
            *m = fila[b.saturating_sub(rb)..(b + rb + 1).min(nb)].iter().fold(f32::MIN, |a, &x| a.max(x));
        }
    }
    let mut picos: Vec<(i32, u32)> = Vec::new(); // (trama, bin), ordenados por tiempo
    let mut max = vec![0f32; nb];
    for (t, fila) in esp.chunks_exact(nb).enumerate() {
        max.fill(f32::MIN);
        for otra in por_bin[t.saturating_sub(rt) * nb..(t + rt + 1).min(nt) * nb].chunks_exact(nb) {
            for (m, &x) in max.iter_mut().zip(otra) {
                *m = m.max(x);
            }
        }
        // umbral por trama y no global: asi la huella no cambia segun lo que suene alrededor
        let umbral = (fila.iter().map(|&x| x as f64).sum::<f64>() / nb as f64) as f32 + 0.5;
        for (b, (&x, &m)) in fila.iter().zip(&max).enumerate() {
            if x == m && x > umbral && x > -3.0 {
                picos.push((t as i32, b as u32));
            }
        }
    }

    for k in 1..=PAREJAS {
        for (&(t0, f0), &(t1, f1)) in picos.iter().zip(picos.iter().skip(k)) {
            let dt = t1 - t0;
            if dt >= 1 && dt <= DT_MAX as i32 {
                hashes.push((f0 << 16) | (f1 << 7) | dt as u32);
                tramas.push(t0);
            }
        }
    }
    (hashes, tramas)
}
