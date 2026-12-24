# Instrucciones para agentes de IA

RadioBlock es **un solo programa en Rust** (`src/`, con lo que va dentro del ejecutable en
`recursos/`). El `README.md` explica cómo funciona y para qué sirve cada archivo; léelo antes de
tocar nada.

- **Simple y ligero.** Un proceso, un archivo SQLite por emisora, sin servicios externos ni claves.
  No añadas paneles, colas de revisión, procesos ni dependencias sin que el usuario lo pida.
- **Nada manual.** El motor aprende solo; nadie marca ni confirma anuncios.
- **Ante la duda, suena la radio.** Un fallo o un retraso del análisis nunca puede dejarla muda.
- **Los números se miden.** Antes de cambiar una constante de `motor.rs`, `huella.rs` o
  `memoria.rs`, pasa una grabación real con `radioblock probar` (`.\arrancar.ps1 probar ...`) antes
  y después.
- Tras cada cambio: `cargo test --release`.
- Todo cambio va a la rama `beta` (commit + push). Nunca a `main` sin que el usuario lo confirme.
- El repo es público: nada de audio, transcripciones, bases de datos ni claves. Lo que aprende el
  motor va a `datos/`; el material antiguo y el de entrenar, a `deteccion-anuncios-test/modelo/data/`
  (los dos ignorados por git).
- `deteccion-anuncios-test/modelo/data/archivo-2026-11-06/` es de solo lectura.
- El servidor asuka está parado: pide permiso antes de arrancar nada allí.
- La versión en Python y la arquitectura anterior a ella (catálogo, juez con Gemini, ciclo) se
  retiraron; están en el historial de git. No las recuperes.
