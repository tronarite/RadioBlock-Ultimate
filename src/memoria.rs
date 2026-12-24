//! Lo aprendido: huellas de los bloques silenciados, en trozos de 5 s. No hay cunas ni catalogo que cuidar.
//!
//! Cuando un trozo guardado vuelve a sonar se reconoce al instante, aunque el texto no parezca un anuncio.
//! Cada vez que suena, el texto de alrededor vota si aquello era publicidad (`si`) o no (`no`): lo que se
//! guardo por error (una sintonia, un corte de noticias) pierde la votacion solo y se borra.
//!
//! Referencia: radioblock/memoria.py. Mismas tablas (vale la misma base de datos): `hashes` son u32 y `frames`
//! u16, little-endian. La usan a la vez el hilo que analiza (casi todo) y el que saca audio (`anotar_bloque`) y la
//! web (`bloques`, `len`): los cerrojos van por dentro y `anotar_bloque` no debe esperar a que se reindexe.

use std::path::Path;
use std::sync::{Mutex, RwLock};

use rusqlite::Connection;

use crate::tipos::Res;

pub const TROZO_S: f64 = 5.0;
/// Coincidencias alineadas para dar por reconocido un trozo (el azar no pasa de 3).
pub const VOTOS: usize = 12;
/// Trozos casi mudos: no identifican nada.
pub const MIN_HUELLAS: usize = 60;
pub const OLVIDO_DIAS: u32 = 60;

pub struct Memoria {
    bd: Mutex<Connection>,
    indice: RwLock<Indice>,
}

/// Hashes de todos los trozos ordenados (con su trama y su trozo) y los votos de cada uno.
struct Indice {
    // a rellenar
}

impl Memoria {
    /// `ruta` puede ser ":memory:". Borra lo que lleva `OLVIDO_DIAS` sin sonar.
    pub fn abrir(ruta: impl AsRef<Path>) -> Res<Self> {
        todo!()
    }

    /// Trozos conocidos.
    pub fn len(&self) -> usize {
        todo!()
    }

    /// [(id, trama en que empieza)] de los trozos conocidos que suenan en estas huellas.
    pub fn buscar(&self, hashes: &[u32], frames: &[i32]) -> Vec<(i64, i32)> {
        todo!()
    }

    /// De 1 (siempre ha sido anuncio) a -1.
    pub fn valor(&self, id: i64) -> f64 {
        todo!()
    }

    pub fn votar(&self, id: i64, anuncio: bool, ahora: f64) -> Res<()> {
        todo!()
    }

    /// Guarda trozos nuevos: (hashes, tramas desde el principio del trozo). Devuelve cuantos.
    pub fn aprender(&self, trozos: &[(Vec<u32>, Vec<i32>)], ahora: f64) -> Res<usize> {
        todo!()
    }

    pub fn anotar_bloque(&self, ini: f64, fin: f64) -> Res<()> {
        todo!()
    }

    /// Bloques silenciados que acaban despues de `desde` (hora Unix), por orden.
    pub fn bloques(&self, desde: f64) -> Res<Vec<(f64, f64)>> {
        todo!()
    }
}
