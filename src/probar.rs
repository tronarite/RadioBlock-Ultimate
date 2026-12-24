//! Pasa una grabacion por el motor de verdad, sin esperar al tiempo real, y dice que silencia.
//!
//!     radioblock probar audio.mp3 [--memoria m.db] [--salida sale.mp3] [--texto] [--pesos p.npz]
//!                       [--modelo small] [--dispositivo auto|cpu|cuda]
//!
//! Referencia: radioblock/probar.py (misma salida, para poder comparar). Motor con `Reloj::Audio(ahora)`.

use crate::tipos::Res;

/// `args`: lo que va detras de `probar`.
pub fn main(args: &[String]) -> Res<()> {
    todo!()
}
