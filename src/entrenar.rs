//! Calcula pesos.npz (lo que distingue el habla de un anuncio). Solo hace falta si se quiere reentrenar.
//!
//!     radioblock entrenar CARPETA [--sin PREFIJO ...] [--salida pesos.npz]
//!
//! CARPETA (privada, no va al repositorio; solo se lee) contiene:
//!     txt/<nombre>.json   [[inicio, fin, palabra], ...] en segundos
//!     verdad.txt          <nombre> <inicio del audio> A|P mmss-mmss ...   (A anuncio, P autopromocion: no se usa)
//!     ejemplos.txt        A|N <texto>                                     (frases sueltas; N = programa)
//!
//! Mismos datos y misma regresion logistica que radioblock/entrenar.py (L2 con C=3 sin penalizar el termino
//! independiente, clases equilibradas, ESCALA 4 y TEMPLE 0.4). Sin --salida escribe radioblock/pesos.npz (desde la
//! raiz del repo), que es el que se incluye al compilar. No guarda los vectores: se recalculan cada vez.

use std::path::{Path, PathBuf};

use crate::clasificador::{DIM, E5, MIN_PALABRAS, Pesos, limpiar, n_palabras};
use crate::motor::{PASO_S, VENTANA_S};
use crate::tipos::Res;

// medidos dejando fuera cada vez la hora que se examina
const ESCALA: f64 = 4.0;
const C: f64 = 3.0;
const TEMPLE: f64 = 0.4;

const USO: &str = "uso: radioblock entrenar CARPETA [--sin PREFIJO ...] [--salida pesos.npz]";

/// Un tramo marcado: (es anuncio, o si no autopromocion; inicio; fin).
type Zona = (bool, f64, f64);

fn leer(ruta: &Path) -> Res<String> {
    Ok(std::fs::read_to_string(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?)
}

/// De verdad.txt: [(nombre, zonas)] en el orden en que aparecen.
fn verdad(texto: &str) -> Res<Vec<(String, Vec<Zona>)>> {
    let mut sale: Vec<(String, f64, Vec<Zona>)> = Vec::new();
    for linea in texto.lines() {
        let p: Vec<&str> = linea.split_whitespace().collect();
        if p.is_empty() {
            continue;
        }
        let mal = || format!("verdad.txt: no entiendo la linea '{linea}'");
        let t0: f64 = p.get(1).and_then(|x| x.parse().ok()).ok_or_else(mal)?;
        let s = |z: &str| -> Option<f64> {
            let corte = z.len().checked_sub(2)?;
            Some((z.get(..corte)?.parse::<u32>().ok()? * 60 + z.get(corte..)?.parse::<u32>().ok()?).into())
        };
        let i = sale.iter().position(|x| x.0 == p[0]).unwrap_or_else(|| {
            sale.push((p[0].to_string(), t0, Vec::new()));
            sale.len() - 1
        });
        let t0 = sale[i].1; // si el nombre se repite, vale la hora de la primera linea
        for par in p[2..].chunks_exact(2) {
            let anuncio = match par[0] {
                "A" => true,
                "P" => false,
                _ => return Err(mal().into()),
            };
            let (a, b) = par[1].split_once('-').ok_or_else(mal)?;
            sale[i].2.push((anuncio, t0 + s(a).ok_or_else(mal)?, t0 + s(b).ok_or_else(mal)?));
        }
    }
    Ok(sale.into_iter().map(|(n, _, z)| (n, z)).collect())
}

/// Las ventanas de una grabacion que se pueden etiquetar, con su clase (true = anuncio).
fn ventanas(pal: &[(f64, f64, String)], zonas: &[Zona]) -> (Vec<String>, Vec<bool>) {
    let (mut textos, mut y) = (Vec::new(), Vec::new());
    let (Some(primera), Some(ultima)) = (pal.first(), pal.last()) else { return (textos, y) };
    // los mismos puntos que np.arange(inicio, fin, PASO_S)
    let (ini, media) = (primera.0, VENTANA_S / 2.0);
    let paso = (ini + PASO_S) - ini;
    for i in 0..((ultima.1 - ini) / PASO_S).ceil().max(0.0) as usize {
        let c = ini + i as f64 * paso;
        let junto: String =
            pal.iter().filter(|p| ((p.0 + p.1) / 2.0 - c).abs() <= media).map(|p| p.2.as_str()).collect();
        let t = limpiar(&junto);
        let cubre = |anuncio: bool| {
            let dentro = zonas.iter().filter(|z| z.0 == anuncio);
            dentro.map(|z| ((c + media).min(z.2) - (c - media).max(z.1)).max(0.0)).sum::<f64>() / VENTANA_S
        };
        let (a, p) = (cubre(true), cubre(false));
        let clase = if a >= 0.6 {
            true
        } else if a + p < 0.05 {
            false
        } else {
            continue;
        };
        if n_palabras(&t) >= MIN_PALABRAS {
            textos.push(t);
            y.push(clase);
        }
    }
    (textos, y)
}

/// La LogisticRegression de sklearn con class_weight="balanced": el (w, b) que minimiza
/// `C * suma_i peso_i * log(1 + exp(-y_i (w.x_i + b))) + |w|^2 / 2`, con x multiplicado por `escala`.
/// Por Newton, que con 385 incognitas llega al minimo exacto en unas pocas vueltas.
fn regresion<const D: usize>(x: &[[f32; D]], y: &[bool], escala: f64, c: f64) -> Res<([f64; D], f64)> {
    let n = D + 1;
    let anuncios = y.iter().filter(|&&v| v).count();
    if x.len() != y.len() || anuncios == 0 || anuncios == y.len() {
        return Err("hacen falta ejemplos de las dos clases".into());
    }
    let peso = |v: bool| c * y.len() as f64 / (2.0 * if v { anuncios } else { y.len() - anuncios } as f64);
    let (peso_si, peso_no) = (peso(true), peso(false));
    let fila = |x: &[f32; D], r: &mut [f64]| {
        for (r, &x) in r.iter_mut().zip(x) {
            *r = f64::from(x) * escala;
        }
        r[D] = 1.0;
    };
    let suma = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let coste = |t: &[f64]| {
        let mut r = vec![0.0; n];
        let perdida: f64 = x
            .iter()
            .zip(y)
            .map(|(x, &v)| {
                fila(x, &mut r);
                let m = if v { -suma(&r, t) } else { suma(&r, t) };
                (if v { peso_si } else { peso_no }) * (m.max(0.0) + (-m.abs()).exp().ln_1p())
            })
            .sum();
        perdida + 0.5 * suma(&t[..D], &t[..D])
    };

    let mut t = vec![0.0; n];
    let mut antes = coste(&t);
    for _ in 0..100 {
        let (mut g, mut h, mut r) = (vec![0.0; n], vec![0.0; n * n], vec![0.0; n]);
        for (x, &v) in x.iter().zip(y) {
            fila(x, &mut r);
            let p = 1.0 / (1.0 + (-suma(&r, &t)).exp());
            let s = if v { peso_si } else { peso_no };
            let (dg, dh) = (s * (p - f64::from(u8::from(v))), s * p * (1.0 - p));
            for i in 0..n {
                g[i] += dg * r[i];
                let a = dh * r[i];
                for (h, r) in h[i * n..i * n + i + 1].iter_mut().zip(&r) {
                    *h += a * r; // solo el triangulo de abajo
                }
            }
        }
        for i in 0..D {
            g[i] += t[i];
            h[i * n + i] += 1.0;
        }
        let d = cholesky(h, &g)?;
        let baja = suma(&g, &d); // cuanto promete bajar este paso
        if baja < 1e-9 {
            break;
        }
        let mut a = 1.0;
        loop {
            let nuevo: Vec<f64> = t.iter().zip(&d).map(|(t, d)| t - a * d).collect();
            let ahora = coste(&nuevo);
            if ahora <= antes - 1e-4 * a * baja {
                (t, antes) = (nuevo, ahora);
                break;
            }
            a /= 2.0;
            if a < 1e-9 {
                return Err("la regresion no converge".into());
            }
        }
    }
    let mut w = [0.0; D];
    w.copy_from_slice(&t[..D]);
    Ok((w, t[D]))
}

/// Resuelve h.d = g con h simetrica definida positiva (solo se mira el triangulo de abajo).
fn cholesky(mut h: Vec<f64>, g: &[f64]) -> Res<Vec<f64>> {
    let n = g.len();
    for i in 0..n {
        for j in 0..=i {
            let s: f64 = h[i * n..i * n + j].iter().zip(&h[j * n..j * n + j]).map(|(a, b)| a * b).sum();
            let v = h[i * n + j] - s;
            h[i * n + j] = if i == j {
                if v.is_nan() || v <= 0.0 {
                    return Err("la regresion no converge".into());
                }
                v.sqrt()
            } else {
                v / h[j * n + j]
            };
        }
    }
    let mut d = g.to_vec();
    for i in 0..n {
        let s: f64 = (0..i).map(|k| h[i * n + k] * d[k]).sum();
        d[i] = (d[i] - s) / h[i * n + i];
    }
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| h[k * n + i] * d[k]).sum();
        d[i] = (d[i] - s) / h[i * n + i];
    }
    Ok(d)
}

/// `args`: lo que va detras de `entrenar`.
pub fn main(args: &[String]) -> Res<()> {
    let (mut carpeta, mut sin) = (None, Vec::new());
    let mut salida = PathBuf::from("radioblock/pesos.npz");
    let mut a = args.iter().peekable();
    while let Some(x) = a.next() {
        match x.as_str() {
            "--sin" => {
                while let Some(s) = a.next_if(|s| !s.starts_with("--")) {
                    sin.push(s.as_str());
                }
            }
            "--salida" => salida = a.next().ok_or(USO)?.into(),
            x if !x.starts_with('-') && carpeta.is_none() => carpeta = Some(PathBuf::from(x)),
            _ => return Err(USO.into()),
        }
    }
    let carpeta = carpeta.ok_or(USO)?;
    let grabaciones = verdad(&leer(&carpeta.join("verdad.txt"))?)?;
    let clas = E5::abrir(6, Pesos::incluidos())?;
    let (mut x, mut y): (Vec<[f32; DIM]>, Vec<bool>) = (Vec::new(), Vec::new());
    for (nombre, zonas) in grabaciones.iter().filter(|g| !sin.iter().any(|s| g.0.starts_with(s))) {
        let ruta = carpeta.join("txt").join(format!("{nombre}.json"));
        let pal: Vec<(f64, f64, String)> =
            serde_json::from_str(&leer(&ruta)?).map_err(|e| format!("{}: {e}", ruta.display()))?;
        let (textos, clases) = ventanas(&pal, zonas);
        x.extend(clas.vectores(&textos)?);
        y.extend(clases);
    }
    let ejemplos = carpeta.join("ejemplos.txt");
    if ejemplos.exists() {
        let mut textos = Vec::new();
        for linea in leer(&ejemplos)?.lines().filter(|l| !l.trim().is_empty()) {
            let (k, t) = linea.split_once(' ').ok_or_else(|| format!("ejemplos.txt: falta el texto en '{linea}'"))?;
            textos.push(t.to_string());
            y.push(k == "A");
        }
        x.extend(clas.vectores(&textos)?);
    }
    let (w, b) = regresion(&x, &y, ESCALA, C)?;
    let pesos = Pesos { w: w.map(|v| (v * ESCALA * TEMPLE) as f32), b: (b * TEMPLE) as f32 };
    pesos.guardar(&salida)?;
    println!("{} ventanas ({} de anuncio) -> {}", y.len(), y.iter().filter(|&&v| v).count(), salida.display());
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn marcas_de_verdad() {
        let v = verdad("x 100.0 A 0002-0110 P 0110-0111\n\ny 0 P 10000-10001\nx 999 A 0200-0201\n").unwrap();
        assert_eq!(v[0], ("x".into(), vec![(true, 102.0, 170.0), (false, 170.0, 171.0), (true, 220.0, 221.0)]));
        assert_eq!(v[1], ("y".into(), vec![(false, 6000.0, 6001.0)]));
        assert!(verdad("x 0 A 0000").is_err() && verdad("x 0 B 0000-0001").is_err() && verdad("x").is_err());
    }

    #[test]
    fn ventanas_etiquetadas() {
        // una palabra por segundo durante un minuto; anuncio del 20 al 40
        let pal: Vec<(f64, f64, String)> = (0..60).map(|i| (i as f64, i as f64 + 1.0, format!(" p{i}"))).collect();
        let (textos, y) = ventanas(&pal, &[(true, 20.0, 40.0)]);
        // c = 0, 5, ... 55: programa hasta c=10 y desde c=50, anuncio de c=25 a c=35; las mezcladas se descartan
        assert_eq!(y, [false, false, false, true, true, true, false, false]);
        assert!(textos[0].starts_with("p0 p1 ") && textos[0].ends_with(" p9"));
    }

    /// Referencia: LogisticRegression(C=3, class_weight="balanced", tol=1e-12).fit(4 * X, y) de sklearn 1.10.
    #[test]
    fn regresion_como_sklearn() {
        let x: [[f32; 2]; 8] =
            [[0.5, 0.1], [0.4, -0.2], [-0.3, 0.2], [-0.5, -0.1], [-0.2, 0.4], [0.1, -0.4], [-0.6, 0.3], [0.2, 0.3]];
        let y = [true, true, false, false, false, true, false, false];
        let (w, b) = regresion(&x, &y, 4.0, 3.0).unwrap();
        for (a, b) in [w[0], w[1], b].into_iter().zip(SKLEARN) {
            assert!((a - b).abs() < 1e-5, "{a} != {b}");
        }
        assert!(regresion(&x, &[true; 8], 4.0, 3.0).is_err());
    }

    const SKLEARN: [f64; 3] = [1.412820440335463, -1.3983240432247381, -0.3549076557915587];
}
