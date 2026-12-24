//! Huella acustica (tipo Shazam): reconoce un audio que ya ha sonado, este donde este dentro de la ventana.
//!
//! Solo coincide el mismo audio (el mismo anuncio grabado), no uno parecido.
//! Referencia: radioblock/huella.py (np.hanning simetrica; maximum_filter de scipy con borde "reflect").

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

/// PCM mono a 16 kHz -> (hashes, trama de cada hash), sin orden particular. Las dos listas miden lo mismo.
pub fn huella(pcm: &[f32]) -> (Vec<u32>, Vec<i32>) {
    todo!()
}
