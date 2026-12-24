//! Donde estan las DLL y los modelos (no van en el repo ni dentro del .exe; los descarga preparar.ps1).
//!
//!     <raiz>\whisper-cpu\*.dll      whisper.cpp oficial
//!     <raiz>\whisper-cuda\*.dll     lo mismo con CUDA (opcional; sirve tambien para CPU)
//!     <raiz>\onnxruntime\*.dll
//!     <raiz>\modelos\ggml-small.bin, ggml-silero-v6.2.0.bin, e5\{model_quantized.onnx, tokenizer.json}
//!
//! <raiz> es RADIOBLOCK_NATIVO o, si no, %LOCALAPPDATA%\radioblock (~/.cache/radioblock fuera de Windows).

use std::path::PathBuf;

use crate::tipos::Res;

pub fn raiz() -> PathBuf {
    if let Some(d) = std::env::var_os("RADIOBLOCK_NATIVO") {
        return d.into();
    }
    match std::env::var_os("LOCALAPPDATA") {
        Some(d) => PathBuf::from(d).join("radioblock"),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache").join("radioblock"),
    }
}

/// Carpeta con las DLL de whisper.cpp.
pub fn whisper(cuda: bool) -> PathBuf {
    raiz().join(if cuda { "whisper-cuda" } else { "whisper-cpu" })
}

pub fn onnxruntime() -> PathBuf {
    // ruta completa siempre: Windows trae en System32 un onnxruntime.dll antiguo
    raiz().join("onnxruntime").join(if cfg!(windows) { "onnxruntime.dll" } else { "libonnxruntime.so" })
}

/// `nombre`: base, small, medium o una variante cuantizada (small-q5_1).
pub fn modelo_voz(nombre: &str) -> PathBuf {
    raiz().join("modelos").join(format!("ggml-{nombre}.bin"))
}

pub fn modelo_vad() -> PathBuf {
    raiz().join("modelos").join("ggml-silero-v6.2.0.bin")
}

pub fn e5_red() -> PathBuf {
    raiz().join("modelos").join("e5").join("model_quantized.onnx")
}

pub fn e5_tokenizador() -> PathBuf {
    raiz().join("modelos").join("e5").join("tokenizer.json")
}

/// La ruta como texto, o un error que dice como conseguir lo que falta.
pub fn exigir(p: PathBuf) -> Res<String> {
    if !p.exists() {
        return Err(format!("falta {} (ejecuta .\\preparar.ps1)", p.display()).into());
    }
    Ok(p.to_string_lossy().into_owned())
}
