//! Lo que comparten el motor, los modelos y el servidor. El motor solo ve estos dos `trait`, asi sus pruebas
//! usan dobles sin cargar ningun modelo.

/// Error de cualquier parte: basta con `?`, y para uno propio `Err("texto".into())`.
pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Una palabra y su hora en segundos.
#[derive(Clone, Debug, PartialEq)]
pub struct Palabra {
    pub ini: f64,
    pub fin: f64,
    /// Como la da Whisper: con su espacio delante (" hola") y la puntuacion pegada; se unen sin separador.
    pub texto: String,
}

/// De audio a palabras. Un solo modelo para todas las emisoras: la implementacion se turna por dentro.
pub trait Oido: Send + Sync {
    /// `pcm`: mono f32 a 16 kHz. Las horas cuentan desde el principio de `pcm`.
    fn palabras(&self, pcm: &[f32]) -> Res<Vec<Palabra>>;
}

/// De texto a evidencia.
pub trait Clasificador: Send + Sync {
    /// Una nota por texto: positivo = anuncio, negativo = programa.
    fn evidencia(&self, textos: &[String]) -> Res<Vec<f64>>;
}
