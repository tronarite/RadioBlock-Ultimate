//! Calcula pesos.npz (lo que distingue el habla de un anuncio). Solo hace falta si se quiere reentrenar.
//!
//!     radioblock entrenar CARPETA [--sin PREFIJO ...] [--salida pesos.npz]
//!
//! Mismos datos y misma regresion logistica que radioblock/entrenar.py (L2 con C=3 sin penalizar el termino
//! independiente, clases equilibradas, ESCALA 4 y TEMPLE 0.4). Sin --salida escribe radioblock/pesos.npz, que es
//! el que se incluye al compilar. `motor::PASO_S` y `motor::VENTANA_S` dan las ventanas.

use crate::tipos::Res;

/// `args`: lo que va detras de `entrenar`.
pub fn main(args: &[String]) -> Res<()> {
    todo!()
}
