//! Alrededor del motor: recibe la emisora por internet, emite el resultado en MP3 y sirve la pagina.
//!
//! Referencia: radioblock/servidor.py. Hilos y `std::net` (un hilo por conexion); sin async. Los dos ffmpeg
//! (decodificar y codificar MP3) son procesos aparte, como en Python. Rutas: "/", "/icono.svg", "/estado.json",
//! "/{clave}/directo.mp3".

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::motor::Motor;
use crate::tipos::{Clasificador, Oido, Res};

const PAGINA: &str = include_str!("../radioblock/web/index.html");
const ICONO: &[u8] = include_bytes!("../radioblock/web/icono.svg");

/// Ruta de ffmpeg (PATH o, en Windows, la carpeta de winget), o un error que dice como instalarlo.
pub fn ffmpeg() -> Res<PathBuf> {
    todo!()
}

pub struct Emisora {
    clave: String,
    nombre: String,
    url: String,
    motor: Motor, // su memoria: motor.memoria()
}

impl Emisora {
    /// Abre `datos/{clave}.db` y arranca los hilos que reciben y analizan.
    pub fn nueva(
        clave: &str,
        nombre: &str,
        url: &str,
        oido: Arc<dyn Oido>,
        clas: Arc<dyn Clasificador>,
        datos: &Path,
    ) -> Res<Arc<Emisora>> {
        todo!()
    }
}

/// Sirve la pagina y los directos; solo vuelve si no puede.
pub fn servir(host: &str, puerto: u16, emisoras: Vec<Arc<Emisora>>) -> Res<()> {
    todo!()
}
