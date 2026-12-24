//! radioblock [emisora o URL ...]      (sin nada: ser)
//! radioblock probar audio.mp3 ...
//! radioblock entrenar CARPETA ...

mod clasificador;
mod entrenar;
mod huella;
mod memoria;
mod motor;
mod nativo;
mod oido;
mod probar;
mod servidor;
mod tipos;

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use serde_json::Value;

use crate::clasificador::{E5, Pesos};
use crate::oido::{Dispositivo, Whisper};
use crate::tipos::{Clasificador, Oido, Res};

/// Las emisoras conocidas: clave -> {nombre, url}.
const EMISORAS: &str = include_str!("../radioblock/emisoras.json");

/// Separa `args` en lo suelto y las opciones: las de `valores` llevan algo detras (`--x v` o `--x=v`).
fn opciones(args: &[String], valores: &[&str], marcas: &[&str]) -> Res<(Vec<String>, HashMap<String, String>)> {
    let (mut sueltos, mut op) = (Vec::new(), HashMap::new());
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let (nombre, junto) = a.split_once('=').map_or((a.as_str(), None), |(n, v)| (n, Some(v)));
        if !a.starts_with('-') {
            sueltos.push(a.clone());
        } else if marcas.contains(&a.as_str()) {
            op.insert(a.clone(), String::new());
        } else if valores.contains(&nombre) {
            let v = junto.map(str::to_owned).or_else(|| args.next().cloned());
            op.insert(nombre.to_owned(), v.ok_or_else(|| format!("falta el valor de {nombre}"))?);
        } else {
            return Err(format!("opcion desconocida: {a}").into());
        }
    }
    Ok((sueltos, op))
}

fn dispositivo(texto: Option<&String>) -> Res<Dispositivo> {
    match texto.map_or("auto", String::as_str) {
        "auto" => Ok(Dispositivo::Auto),
        "cpu" => Ok(Dispositivo::Cpu),
        "cuda" => Ok(Dispositivo::Cuda),
        otro => Err(format!("--dispositivo: '{otro}' no vale (auto, cpu, cuda)").into()),
    }
}

/// Clave (la de la web y la base de datos) y nombre de una URL o un archivo. Igual que radioblock/__main__.py.
fn clave_y_nombre(e: &str) -> (String, String) {
    let tallo = || Path::new(e).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (texto, nombre) = match e.split_once("://") {
        Some((_, resto)) => {
            let (red, resto) = resto.split_at(resto.find(['/', '?', '#']).unwrap_or(resto.len()));
            let mut ruta = &resto[..resto.find(['?', '#']).unwrap_or(resto.len())];
            // como urlparse: los ;parametros del ultimo tramo no cuentan
            let ultimo = ruta.rfind('/').unwrap_or(0);
            if let Some(i) = ruta[ultimo..].find(';') {
                ruta = &ruta[..ultimo + i];
            }
            (format!("{red}{ruta}"), if red.is_empty() { tallo() } else { red.to_owned() })
        }
        None => (tallo(), tallo()),
    };
    let tramos = texto.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|t| !t.is_empty());
    (tramos.collect::<Vec<_>>().join("-").to_lowercase(), nombre)
}

struct Elegida {
    clave: String,
    nombre: String,
    url: String,
}

fn elegir(pedidas: &[String]) -> Res<Vec<Elegida>> {
    let lista: Value = serde_json::from_str(EMISORAS)?;
    let mut elegidas: Vec<Elegida> = Vec::new();
    for e in pedidas {
        let nueva = if let Some(c) = lista.get(e.as_str()) {
            let campo = |n: &str| c[n].as_str().unwrap_or_default().to_owned();
            Elegida { clave: e.clone(), nombre: campo("nombre"), url: campo("url") }
        } else if e.contains("://") || Path::new(e).exists() {
            let (clave, nombre) = clave_y_nombre(e);
            Elegida { clave, nombre, url: e.clone() }
        } else {
            let mut claves: Vec<&String> = lista.as_object().into_iter().flat_map(|o| o.keys()).collect();
            claves.sort_by_key(|k| EMISORAS.find(&format!("\"{k}\""))); // en el orden del archivo
            let claves: Vec<&str> = claves.into_iter().map(String::as_str).collect();
            return Err(format!("No conozco '{e}'. Conocidas: {}. Tambien vale una URL.", claves.join(", ")).into());
        };
        if nueva.clave.is_empty() {
            return Err(format!("No sale ningun nombre de '{e}': renombra el archivo").into());
        }
        match elegidas.iter().find(|x| x.clave == nueva.clave) {
            Some(x) if x.url == nueva.url => {}
            Some(x) => {
                return Err(format!(
                    "'{}' y '{}' se llamarian igual ('{}') y compartirian memoria: deja solo una",
                    x.url, nueva.url, nueva.clave
                )
                .into());
            }
            None => elegidas.push(nueva),
        }
    }
    Ok(elegidas)
}

/// `args`: las emisoras y las opciones --host 127.0.0.1, --puerto 8070, --datos datos, --modelo small,
/// --dispositivo auto|cpu|cuda. Una URL o un archivo tambien valen como emisora (ver radioblock/__main__.py).
/// Un solo `Whisper` y un solo `E5` (con 2 hilos) para todas.
fn emitir(args: &[String]) -> Res<()> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "radioblock [emisora o URL ...] [--host 127.0.0.1] [--puerto 8070] [--datos datos] [--modelo small] \
             [--dispositivo auto|cpu|cuda]\nradioblock probar audio.mp3 ...\nradioblock entrenar CARPETA ..."
        );
        return Ok(());
    }
    let (mut pedidas, op) = opciones(args, &["--host", "--puerto", "--datos", "--modelo", "--dispositivo"], &[])?;
    if pedidas.is_empty() {
        pedidas.push("ser".into());
    }
    let o = |nombre: &str, otro: &str| op.get(nombre).cloned().unwrap_or_else(|| otro.into());
    let (host, datos, modelo) = (o("--host", "127.0.0.1"), o("--datos", "datos"), o("--modelo", "small"));
    let puerto: u16 = o("--puerto", "8070").parse().map_err(|_| "--puerto tiene que ser un numero de puerto")?;
    let donde = dispositivo(op.get("--dispositivo"))?;
    let elegidas = elegir(&pedidas)?;
    // lo que puede fallar, antes de cargar los modelos
    servidor::ffmpeg()?;
    let oyente = servidor::abrir_puerto(&host, puerto)?;
    std::fs::create_dir_all(&datos)?;

    println!("Cargando modelos (la primera vez se descargan)...");
    let oido = Whisper::abrir(&modelo, "es", donde, 4)?;
    let clas: Arc<dyn Clasificador> = Arc::new(E5::abrir(2, Pesos::incluidos())?);
    println!("Modelo de voz {modelo} en {}", oido.dispositivo());
    let oido: Arc<dyn Oido> = Arc::new(oido);
    let emisoras = elegidas
        .iter()
        .map(|e| servidor::Emisora::nueva(&e.clave, &e.nombre, &e.url, oido.clone(), clas.clone(), Path::new(&datos)))
        .collect::<Res<Vec<_>>>()?;
    servidor::servir(oyente, &host, puerto, emisoras)
}

fn main() -> ExitCode {
    // La cache de nucleos CUDA por defecto (1 GB) se llena y habria que recompilarlos (~1 min) al arrancar.
    if std::env::var_os("CUDA_CACHE_MAXSIZE").is_none() {
        // SAFETY: todavia no hay mas hilos.
        unsafe { std::env::set_var("CUDA_CACHE_MAXSIZE", "4294967296") };
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hecho = match args.first().map(String::as_str) {
        Some("probar") => probar::main(&args[1..]),
        Some("entrenar") => entrenar::main(&args[1..]),
        _ => emitir(&args),
    };
    match hecho {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn textos(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn claves_como_en_python() {
        let c = |e| clave_y_nombre(e).0;
        assert_eq!(c("https://Ejemplo.com:8000/radio/Directo.mp3?t=1"), "ejemplo-com-8000-radio-directo-mp3");
        assert_eq!(c("http://a.es/b_c/;stream.mp3"), "a-es-b_c");
        assert_eq!(c(r"C:\musica\Canción de España (1).mp3"), "canción-de-españa-1");
        assert_eq!(clave_y_nombre("http://a.es/x").1, "a.es");
    }

    #[test]
    fn claves_que_chocan_dan_error() {
        assert_eq!(elegir(&textos(&["ser", "ser", "cope"])).unwrap().len(), 2);
        let e = elegir(&textos(&["http://a.es/x", "https://a.es/x"])).err().unwrap();
        assert!(e.to_string().contains("se llamarian igual"));
        let e = elegir(&textos(&["nada"])).err().unwrap().to_string();
        assert!(e.contains("Conocidas: ser, cope, ondacero, los40, dial, kiss."), "{e}");
    }

    #[test]
    fn opciones_sueltas_y_con_valor() {
        let a = textos(&["ser", "--puerto", "9000", "--datos=x", "--texto"]);
        let (s, o) = opciones(&a, &["--puerto", "--datos"], &["--texto"]).unwrap();
        assert_eq!((s, o["--puerto"].as_str(), o["--datos"].as_str()), (textos(&["ser"]), "9000", "x"));
        assert!(opciones(&textos(&["--nada"]), &[], &[]).is_err());
    }
}
