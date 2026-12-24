//! De texto a evidencia: cuanto suena a anuncio lo que se esta diciendo (positivo = anuncio, negativo = programa).
//!
//! multilingual-e5-small (ONNX cuantizado, en CPU) resume el texto en 384 numeros y `pesos.npz` (385 numeros,
//! los calcula entrenar) los convierte en una nota. No depende de la emisora.
//!
//! Comprobado contra Python (mismos tokens y misma nota hasta la 5.a cifra) con:
//! - tokenizers: `Tokenizer::from_file`, relleno BatchLongest con pad_id 1 y "<pad>", corte a 128,
//!   `encode_batch(textos con "query: " delante, true)`.
//! - ort: `ort::init_from(nativo::onnxruntime())?.with_telemetry(false).build()?` y
//!   `Session::builder(&ambiente)?.with_intra_threads(hilos)?.commit_from_file(..)`. Entradas i64 [n, l]:
//!   input_ids, attention_mask, token_type_ids (ceros). Salida [n, l, 384]: media con la mascara y norma 1.
//! - np.savez no comprime: cada "x.npy" va tal cual tras su cabecera zip (30 bytes + nombre + extra), pero con
//!   zip64, asi que el tamano hay que sacarlo de la cabecera del .npy, no de la del zip.

use std::path::Path;
use std::sync::Mutex;

use ort::session::Session;
use tokenizers::Tokenizer;

use crate::tipos::{Clasificador, Res};

pub const DIM: usize = 384;
/// Musica o silencio: algo mas de programa que de anuncio, y que decidan los vecinos.
pub const SIN_PALABRAS: f64 = -1.5;
pub const MIN_PALABRAS: usize = 5;
pub const TOPE: f64 = 4.0;

const PESOS: &[u8] = include_bytes!("../radioblock/pesos.npz");

/// Quita lo que la transcripcion se inventa con musica: coletillas y bucles ("no, no, no, no...").
pub fn limpiar(texto: &str) -> String {
    todo!()
}

pub struct Pesos {
    pub w: [f32; DIM],
    pub b: f32,
}

impl Pesos {
    /// Los que van dentro del programa.
    pub fn incluidos() -> Self {
        Self::de_npz(PESOS).expect("pesos.npz incluido")
    }

    pub fn leer(ruta: &Path) -> Res<Self> {
        Self::de_npz(&std::fs::read(ruta)?)
    }

    /// Mismo formato que escribe numpy (`w` float32[384], `b` float32).
    pub fn de_npz(datos: &[u8]) -> Res<Self> {
        todo!()
    }

    /// Tiene que poder leerlo tambien `np.load`.
    pub fn guardar(&self, ruta: &Path) -> Res<()> {
        todo!()
    }
}

pub struct E5 {
    tk: Tokenizer,
    red: Mutex<Session>, // `run` pide &mut
    pesos: Pesos,
}

impl E5 {
    /// `hilos`: 2 para escuchar, 6 para entrenar.
    pub fn abrir(hilos: usize, pesos: Pesos) -> Res<Self> {
        todo!()
    }

    /// Un vector de norma 1 por texto, en lotes de 32.
    pub fn vectores(&self, textos: &[String]) -> Res<Vec<[f32; DIM]>> {
        todo!()
    }
}

impl Clasificador for E5 {
    fn evidencia(&self, textos: &[String]) -> Res<Vec<f64>> {
        todo!()
    }
}
