//! De texto a evidencia: cuanto suena a anuncio lo que se esta diciendo (positivo = anuncio, negativo = programa).
//!
//! multilingual-e5-small (ONNX cuantizado, en CPU) resume el texto en 384 numeros y `pesos.npz` (385 numeros,
//! los calcula entrenar) los convierte en una nota. No depende de la emisora.
//!
//! Referencia: radioblock/clasificador.py. El modelo int8 cuantiza por lote, asi que la nota de un texto cambia un
//! poco segun con quien vaya: los lotes (32, en orden) tienen que ser los mismos que en Python.

use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};

use fancy_regex::Regex;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use tokenizers::{PaddingParams, PaddingStrategy, Tokenizer, TruncationParams};

use crate::nativo;
use crate::tipos::{Clasificador, Res};

pub const DIM: usize = 384;
/// Musica o silencio: algo mas de programa que de anuncio, y que decidan los vecinos.
pub const SIN_PALABRAS: f64 = -1.5;
pub const MIN_PALABRAS: usize = 5;
pub const TOPE: f64 = 4.0;

const PESOS: &[u8] = include_bytes!("../radioblock/pesos.npz");

// en Python \x1c-\x1f tambien son espacios
static COLETILLAS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"¡?Suscríbete!?|Subtítulos [^\s\x1c-\x1f]+\.org[^\s\x1c-\x1f]*").expect("expresion fija")
});

/// Lo que Python entiende por espacio (`\s`, `split`, `strip`).
pub fn es_espacio(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Cuantas palabras ve `str.split()` de Python.
pub fn n_palabras(texto: &str) -> usize {
    texto.split(es_espacio).filter(|p| !p.is_empty()).count()
}

/// Quita lo que la transcripcion se inventa con musica: coletillas y bucles ("no, no, no, no...").
pub fn limpiar(texto: &str) -> String {
    let sin = COLETILLAS.replace_all(texto, "");
    sin_bucles(&sin).trim_matches(es_espacio).to_string()
}

/// `re.sub(r"(\b[^\s]+(?:\s+[^\s]+){0,3}?)(?:\s+\1){3,}", r"\1", texto)`, a mano: las referencias atras obligan
/// a un motor con vuelta atras, que en textos largos se rinde a medias.
fn sin_bucles(texto: &str) -> String {
    let c: Vec<char> = texto.chars().collect();
    let mut sale = String::with_capacity(texto.len());
    let mut i = 0;
    while i < c.len() {
        match bucle(&c, i) {
            Some((fin_grupo, fin)) => {
                sale.extend(&c[i..fin_grupo]);
                i = fin;
            }
            None => {
                sale.push(c[i]);
                i += 1;
            }
        }
    }
    sale
}

/// Si en `i` empieza un grupo de 1 a 4 palabras seguido de otras 3 copias o mas: (fin del grupo, fin de las copias).
fn bucle(c: &[char], i: usize) -> Option<(usize, usize)> {
    let de_palabra = |x: char| x.is_alphanumeric() || x == '_';
    // \b: a un lado letra o numero y al otro no
    if es_espacio(c[i]) || (i > 0 && de_palabra(c[i - 1])) == de_palabra(c[i]) {
        return None;
    }
    let salta =
        |desde: usize, espacios: bool| desde + c[desde..].iter().take_while(|&&x| es_espacio(x) == espacios).count();
    let mut g = salta(i, false);
    for extra in 0..4 {
        if extra > 0 {
            let s = salta(g, true);
            if s == c.len() {
                return None;
            }
            g = salta(s, false);
        }
        let grupo = &c[i..g];
        let (mut fin, mut copias) = (g, 0);
        loop {
            let s = salta(fin, true);
            if s == fin || !c[s..].starts_with(grupo) {
                break;
            }
            fin = s + grupo.len();
            copias += 1;
        }
        if copias >= 3 {
            return Some((g, fin));
        }
    }
    None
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
        Self::de_npz(&std::fs::read(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?)
    }

    /// Mismo formato que escribe numpy (`w` float32[384], `b` float32).
    pub fn de_npz(datos: &[u8]) -> Res<Self> {
        let (mut w, mut b) = (None, None);
        let mut i = 0;
        // entradas seguidas: cabecera zip de 30 bytes, nombre, extra y el .npy tal cual
        while datos.get(i..i + 4) == Some(b"PK\x03\x04") {
            let cab = datos.get(i..i + 30).ok_or("npz cortado")?;
            if u16::from_le_bytes([cab[8], cab[9]]) != 0 {
                return Err("npz comprimido: guardalo con np.savez, no con savez_compressed".into());
            }
            let (ln, le) = (u16::from_le_bytes([cab[26], cab[27]]), u16::from_le_bytes([cab[28], cab[29]]));
            let nombre = datos.get(i + 30..i + 30 + usize::from(ln)).ok_or("npz cortado")?;
            let ini = i + 30 + usize::from(ln) + usize::from(le);
            // np.savez escribe con zip64: el tamano de verdad hay que sacarlo de la cabecera del .npy
            let (valores, largo) = leer_npy(datos.get(ini..).ok_or("npz cortado")?)?;
            match nombre {
                b"w.npy" => w = Some(valores),
                b"b.npy" => b = Some(valores),
                _ => {}
            }
            i = ini + largo;
        }
        let w: [f32; DIM] = w.ok_or("al npz le falta w")?.try_into().map_err(|_| "w no tiene 384 numeros")?;
        match b.ok_or("al npz le falta b")?[..] {
            [b] => Ok(Self { w, b }),
            _ => Err("b no es un numero".into()),
        }
    }

    /// Tiene que poder leerlo tambien `np.load`.
    pub fn guardar(&self, ruta: &Path) -> Res<()> {
        let entradas = [("w.npy", escribir_npy(&self.w, "(384,)")), ("b.npy", escribir_npy(&[self.b], "()"))];
        let (mut zip, mut indice) = (Vec::new(), Vec::new());
        for (nombre, npy) in &entradas {
            let donde = zip.len() as u32;
            // version 2.0, sin banderas ni compresion, fecha 1-1-1980; CRC, tamanos, largo del nombre y sin extra
            let mut comun = vec![20, 0, 0, 0, 0, 0, 0, 0, 0x21, 0];
            comun.extend(crc32(npy).to_le_bytes());
            comun.extend((npy.len() as u32).to_le_bytes());
            comun.extend((npy.len() as u32).to_le_bytes());
            comun.extend((nombre.len() as u16).to_le_bytes());
            comun.extend([0, 0]);
            zip.extend(b"PK\x03\x04");
            zip.extend(&comun);
            zip.extend(nombre.as_bytes());
            zip.extend(npy);
            indice.extend(b"PK\x01\x02\x14\x00");
            indice.extend(&comun);
            indice.extend([0; 10]); // comentario, disco y atributos
            indice.extend(donde.to_le_bytes());
            indice.extend(nombre.as_bytes());
        }
        let (donde, largo) = (zip.len() as u32, indice.len() as u32);
        zip.extend(indice);
        zip.extend(b"PK\x05\x06\0\0\0\0\x02\x00\x02\x00");
        zip.extend(largo.to_le_bytes());
        zip.extend(donde.to_le_bytes());
        zip.extend([0, 0]);
        std::fs::write(ruta, zip).map_err(|e| format!("{}: {e}", ruta.display()))?;
        Ok(())
    }
}

/// Un .npy de float32: sus numeros y cuanto ocupa entero.
fn leer_npy(d: &[u8]) -> Res<(Vec<f32>, usize)> {
    if d.get(..6) != Some(b"\x93NUMPY") || d.len() < 12 {
        return Err("el npz no tiene dentro un .npy".into());
    }
    let (ini, n) = if d[6] == 1 {
        (10, usize::from(u16::from_le_bytes([d[8], d[9]])))
    } else {
        (12, u32::from_le_bytes([d[8], d[9], d[10], d[11]]) as usize)
    };
    let cab = std::str::from_utf8(d.get(ini..ini + n).ok_or("npy cortado")?)?;
    if !cab.contains("'<f4'") {
        return Err("los pesos tienen que ser float32".into());
    }
    let forma = cab.split("'shape': (").nth(1).and_then(|x| x.split(')').next()).ok_or("npy sin forma")?;
    let mut elementos = 1usize;
    for x in forma.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        elementos = elementos.checked_mul(x.parse()?).ok_or("npy imposible")?;
    }
    let fin = elementos.checked_mul(4).and_then(|x| x.checked_add(ini + n)).ok_or("npy imposible")?;
    let valores = d.get(ini + n..fin).ok_or("npy cortado")?;
    Ok((valores.chunks_exact(4).map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]])).collect(), fin))
}

fn escribir_npy(valores: &[f32], forma: &str) -> Vec<u8> {
    let mut cab = format!("{{'descr': '<f4', 'fortran_order': False, 'shape': {forma}, }}");
    // como numpy: los datos empiezan en un multiplo de 64
    let relleno = 63 - (10 + cab.len()) % 64;
    cab.push_str(&" ".repeat(relleno));
    cab.push('\n');
    let mut d = b"\x93NUMPY\x01\x00".to_vec();
    d.extend((cab.len() as u16).to_le_bytes());
    d.extend(cab.as_bytes());
    d.extend(valores.iter().flat_map(|x| x.to_le_bytes()));
    d
}

/// El de zip; Python lo comprueba al leer.
fn crc32(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |mut c, &x| {
        c ^= u32::from(x);
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
        }
        c
    })
}

/// El ambiente de onnxruntime: uno por proceso, y no se puede volver a crear.
fn ambiente() -> Res<Environment> {
    static AMBIENTE: Mutex<Option<Environment>> = Mutex::new(None);
    let mut a = AMBIENTE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(a) = a.as_ref() {
        return Ok(a.clone());
    }
    let dll = nativo::onnxruntime();
    nativo::exigir(dll.clone())?;
    let nuevo =
        ort::init_from(dll).map_err(|e| e.to_string())?.with_telemetry(false).build().map_err(|e| e.to_string())?;
    Ok(a.insert(nuevo).clone())
}

pub struct E5 {
    tk: Tokenizer,
    red: Mutex<Session>, // `run` pide &mut
    con_tipos: bool,
    pesos: Pesos,
}

impl E5 {
    /// `hilos`: 2 para escuchar, 6 para entrenar.
    pub fn abrir(hilos: usize, pesos: Pesos) -> Res<Self> {
        let mut tk = Tokenizer::from_file(nativo::exigir(nativo::e5_tokenizador())?).map_err(|e| e.to_string())?;
        tk.with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::BatchLongest,
            pad_id: 1,
            pad_token: "<pad>".into(),
            ..Default::default()
        }));
        tk.with_truncation(Some(TruncationParams { max_length: 128, ..Default::default() }))
            .map_err(|e| e.to_string())?;
        let modelo = nativo::exigir(nativo::e5_red())?;
        let red = Session::builder(&ambiente()?)
            .map_err(|e| e.to_string())?
            .with_intra_threads(hilos)
            .map_err(|e| e.to_string())?
            .commit_from_file(modelo)
            .map_err(|e| e.to_string())?;
        let con_tipos = red.inputs().iter().any(|i| i.name() == "token_type_ids");
        Ok(Self { tk, red: Mutex::new(red), con_tipos, pesos })
    }

    /// Un vector de norma 1 por texto, en lotes de 32.
    pub fn vectores(&self, textos: &[String]) -> Res<Vec<[f32; DIM]>> {
        let mut sale = Vec::with_capacity(textos.len());
        for lote in textos.chunks(32) {
            let con: Vec<String> = lote.iter().map(|t| format!("query: {t}")).collect();
            let e = self.tk.encode_batch(con, true).map_err(|e| e.to_string())?;
            let (n, l) = (e.len(), e[0].get_ids().len());
            let ids: Vec<i64> = e.iter().flat_map(|x| x.get_ids().iter().map(|&v| i64::from(v))).collect();
            let masc: Vec<i64> = e.iter().flat_map(|x| x.get_attention_mask().iter().map(|&v| i64::from(v))).collect();
            let tensor = |v: Vec<i64>| Tensor::from_array(([n, l], v));
            let mut entradas = ort::inputs![
                "input_ids" => tensor(ids)?,
                "attention_mask" => tensor(masc.clone())?,
            ];
            if self.con_tipos {
                entradas.push(("token_type_ids".into(), tensor(vec![0; n * l])?.into()));
            }
            let mut red = self.red.lock().unwrap_or_else(PoisonError::into_inner);
            let salida = red.run(entradas)?;
            let (forma, h) = salida[0].try_extract_tensor::<f32>()?;
            if forma[..] != [n as i64, l as i64, DIM as i64] {
                return Err(format!("el modelo da una forma inesperada: {forma:?}").into());
            }
            // en f64, como numpy al multiplicar float32 por la mascara int64
            for (fila, m) in h.chunks_exact(l * DIM).zip(masc.chunks_exact(l)) {
                let mut v = [0f64; DIM];
                for (trozo, _) in fila.chunks_exact(DIM).zip(m).filter(|(_, m)| **m == 1) {
                    for (s, &x) in v.iter_mut().zip(trozo) {
                        *s += f64::from(x);
                    }
                }
                let cuantos = m.iter().sum::<i64>() as f64;
                v.iter_mut().for_each(|x| *x /= cuantos);
                let norma = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                sale.push(v.map(|x| (x / norma) as f32));
            }
        }
        Ok(sale)
    }
}

impl Clasificador for E5 {
    fn evidencia(&self, textos: &[String]) -> Res<Vec<f64>> {
        let mut e = vec![SIN_PALABRAS; textos.len()];
        let (con, limpios): (Vec<usize>, Vec<String>) =
            textos.iter().map(|t| limpiar(t)).enumerate().filter(|(_, t)| n_palabras(t) >= MIN_PALABRAS).unzip();
        for (i, v) in con.into_iter().zip(self.vectores(&limpios)?) {
            let nota = v.iter().zip(&self.pesos.w).map(|(a, b)| a * b).sum::<f32>() + self.pesos.b;
            e[i] = f64::from(nota).clamp(-TOPE, TOPE);
        }
        Ok(e)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn limpiar_como_python() {
        for (entra, sale) in [
            ("no, no, no, no, no, no,", "no,"),
            ("la la la", "la la la"),
            ("la la la la", "la"),
            ("vamos a ver vamos a ver vamos a ver vamos a ver ya", "vamos a ver ya"),
            ("no no no nombre", "nombre"), // la ultima copia puede ser el principio de otra palabra
            ("¡Suscríbete! ¡Suscríbete! hola", "hola"),
            ("Subtítulos por la comunidad de Amara.org", "Subtítulos por la comunidad de Amara.org"),
            ("y Subtítulos www.amara.org, fin", "y  fin"),
            ("¿ya? ¿ya? ¿ya? ¿ya?", "¿ya? ¿ya? ¿ya? ¿ya?"), // sin \b delante de ¿
            ("  hola \u{1c} ", "hola"),
        ] {
            assert_eq!(limpiar(entra), sale, "{entra:?}");
        }
        assert_eq!(limpiar(&"palabra ".repeat(20_000)), "palabra");
    }

    #[test]
    fn pesos_de_ida_y_vuelta() {
        let p = Pesos::incluidos();
        assert!(p.w.iter().any(|&x| x != 0.0));
        let ruta = std::env::temp_dir().join(format!("rb-pesos-{}.npz", std::process::id()));
        p.guardar(&ruta).unwrap();
        let q = Pesos::leer(&ruta).unwrap();
        std::fs::remove_file(&ruta).unwrap();
        assert_eq!((p.w, p.b), (q.w, q.b));
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        for n in 0..PESOS.len().min(600) {
            assert!(Pesos::de_npz(&PESOS[..n]).is_err()); // cortado: error, no panico
        }
    }

    /// datos/base/golden lo genera datos/base/golden.py con la version Python; sin el (o sin modelos) se salta.
    #[test]
    fn igual_que_python() {
        let g = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("datos/base/golden");
        if !g.join("evidencia_solo.f64").exists() {
            return;
        }
        let lineas = |n: &str| -> Vec<String> {
            std::fs::read_to_string(g.join(n)).unwrap().split_terminator('\n').map(String::from).collect()
        };
        let textos = lineas("textos.txt");
        let limpios: Vec<String> = textos.iter().map(|t| limpiar(t)).collect();
        assert_eq!(limpios, lineas("limpios.txt"));

        let cuatro = |n: &str| -> Vec<[u8; 4]> {
            std::fs::read(g.join(n)).unwrap().chunks_exact(4).map(|b| b.try_into().unwrap()).collect()
        };
        let con: Vec<usize> = cuatro("con_palabras.u32").into_iter().map(|b| u32::from_le_bytes(b) as usize).collect();
        assert_eq!(con, (0..limpios.len()).filter(|&i| n_palabras(&limpios[i]) >= MIN_PALABRAS).collect::<Vec<_>>());
        let w: Vec<f32> = cuatro("pesos_w.f32").into_iter().map(f32::from_le_bytes).collect();
        let pesos = Pesos { w: w.try_into().unwrap(), b: f32::from_le_bytes(cuatro("pesos_b.f32")[0]) };
        if !nativo::e5_red().exists() || !nativo::onnxruntime().exists() {
            return;
        }
        let e5 = E5::abrir(2, pesos).unwrap();
        let elegidos: Vec<String> = con.iter().map(|&i| limpios[i].clone()).collect();

        let mut tokens = cuatro("tokens.bin").into_iter().map(u32::from_le_bytes);
        for t in &elegidos {
            let e = e5.tk.encode(format!("query: {t}"), true).unwrap();
            let ids: Vec<u32> =
                e.get_ids().iter().zip(e.get_attention_mask()).filter(|x| *x.1 == 1).map(|x| *x.0).collect();
            let n = tokens.next().unwrap() as usize;
            assert_eq!(ids, tokens.by_ref().take(n).collect::<Vec<_>>(), "tokens de {t:?}");
        }

        let compara = |fichero: &str, v: &[[f32; DIM]]| {
            let py: Vec<f32> = cuatro(fichero).into_iter().map(f32::from_le_bytes).collect();
            assert_eq!(py.len(), v.len() * DIM);
            let dif = v.iter().flatten().zip(&py).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            println!("{fichero}: diferencia maxima {dif:e}");
            assert!(dif < 1e-4, "{fichero}: {dif}");
        };
        compara("vectores_lote32.f32", &e5.vectores(&elegidos).unwrap());
        let solos: Vec<[f32; DIM]> =
            elegidos.iter().map(|t| e5.vectores(std::slice::from_ref(t)).unwrap()[0]).collect();
        compara("vectores_solo.f32", &solos);

        let notas = |fichero: &str, e: &[f64]| {
            let py: Vec<f64> = std::fs::read(g.join(fichero))
                .unwrap()
                .chunks_exact(8)
                .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
                .collect();
            assert_eq!(py.len(), e.len());
            let dif = e.iter().zip(&py).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            println!("{fichero}: diferencia maxima {dif:e}");
            assert!(dif < 1e-4, "{fichero}: {dif}");
        };
        notas("evidencia_lote32.f64", &e5.evidencia(&textos).unwrap());
        let solas: Vec<f64> = textos.iter().map(|t| e5.evidencia(std::slice::from_ref(t)).unwrap()[0]).collect();
        notas("evidencia_solo.f64", &solas);
    }
}
