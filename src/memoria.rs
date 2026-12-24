//! Lo aprendido: huellas de los bloques silenciados, en trozos de 5 s. No hay cunas ni catalogo que cuidar.
//!
//! Cuando un trozo guardado vuelve a sonar se reconoce al instante, aunque el texto no parezca un anuncio.
//! Cada vez que suena, el texto de alrededor vota si aquello era publicidad (`si`) o no (`no`): lo que se
//! guardo por error (una sintonia, un corte de noticias) pierde la votacion solo y se borra.
//!
//! Lo que lleva `OLVIDO_DIAS` sin sonar se borra, y un id borrado no se vuelve a usar mientras el programa siga
//! abierto (el motor guarda los ids que ha reconocido en los ultimos minutos).
//!
//! Las tablas son las de la version Python (vale la misma base de datos): `hashes` son u32 y `frames`
//! u16, little-endian. La usan a la vez el hilo que analiza (casi todo) y el que saca audio (`anotar_bloque`) y la
//! web (`bloques`, `len`): los cerrojos van por dentro y `anotar_bloque` no debe esperar a que se reindexe.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};

use crate::tipos::Res;

pub const TROZO_S: f64 = 5.0;
/// Coincidencias alineadas para dar por reconocido un trozo (el azar no pasa de 3).
pub const VOTOS: usize = 12;
/// Trozos casi mudos: no identifican nada.
pub const MIN_HUELLAS: usize = 60;
pub const OLVIDO_DIAS: u32 = 60;
/// Cada cuanto se mira, con el programa en marcha, que hay que olvidar.
const REVISION_S: f64 = 3600.0;

pub struct Memoria {
    bd: Mutex<Connection>,
    indice: RwLock<Indice>,
    ultimo_id: AtomicI64,
    revisada: Mutex<f64>, // ultima vez que se olvido
}

/// Hashes de todos los trozos ordenados (con su trama y su trozo) y los votos de cada uno.
#[derive(Default)]
struct Indice {
    huellas: Vec<(u32, i32, i64)>, // (hash, trama, id), ordenadas por hash
    votos: HashMap<i64, [i64; 2]>, // id -> [si, no]
}

impl Indice {
    fn quitar(&mut self, ids: &HashSet<i64>) {
        self.votos.retain(|id, _| !ids.contains(id));
        self.huellas.retain(|x| !ids.contains(&x.2));
    }

    fn anadir(&mut self, id: i64, hashes: &[u8], frames: &[u8], a: &mut Vec<(u32, i32, i64)>) {
        for (h, f) in hashes.as_chunks::<4>().0.iter().zip(frames.as_chunks::<2>().0) {
            a.push((u32::from_le_bytes(*h), u16::from_le_bytes(*f) as i32, id));
        }
    }
}

impl Memoria {
    /// `ruta` puede ser ":memory:". Borra lo que lleva `OLVIDO_DIAS` sin sonar.
    pub fn abrir(ruta: impl AsRef<Path>) -> Res<Self> {
        let bd = Connection::open(ruta.as_ref())?;
        bd.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
             CREATE TABLE IF NOT EXISTS trozo(id INTEGER PRIMARY KEY, si INTEGER, no INTEGER, visto REAL,
                                              hashes BLOB, frames BLOB);
             CREATE TABLE IF NOT EXISTS bloque(ini REAL, fin REAL);",
        )?;
        let ahora = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
        bd.execute("DELETE FROM trozo WHERE visto<?", [ahora - OLVIDO_DIAS as f64 * 86400.0])?;
        let mut indice = Indice::default();
        let mut huellas = Vec::new();
        {
            let mut q = bd.prepare("SELECT id,si,no,hashes,frames FROM trozo")?;
            let mut filas = q.query([])?;
            while let Some(f) = filas.next()? {
                let id: i64 = f.get(0)?;
                indice.votos.insert(id, [f.get(1)?, f.get(2)?]);
                indice.anadir(id, &f.get::<_, Vec<u8>>(3)?, &f.get::<_, Vec<u8>>(4)?, &mut huellas);
            }
        }
        huellas.sort_by_key(|x| x.0);
        indice.huellas = huellas;
        let ultimo_id = indice.votos.keys().copied().max().unwrap_or(0).into();
        Ok(Self { bd: Mutex::new(bd), indice: RwLock::new(indice), ultimo_id, revisada: Mutex::new(ahora) })
    }

    /// Borra lo que lleva `OLVIDO_DIAS` sin sonar. Se puede llamar a menudo: solo mira cada `REVISION_S`.
    pub fn olvidar(&self, ahora: f64) -> Res<()> {
        {
            let mut revisada = self.revisada.lock().unwrap_or_else(PoisonError::into_inner);
            if ahora - *revisada < REVISION_S {
                return Ok(());
            }
            *revisada = ahora;
        }
        let ids: HashSet<i64> = {
            let bd = self.bd();
            let mut q = bd.prepare("DELETE FROM trozo WHERE visto<? RETURNING id")?;
            let filas = q.query_map([ahora - OLVIDO_DIAS as f64 * 86400.0], |f| f.get(0))?;
            filas.collect::<Result<_, _>>()?
        };
        if !ids.is_empty() {
            self.escribir().quitar(&ids);
        }
        Ok(())
    }

    // un panic en otro hilo no puede dejar la memoria inservible
    fn bd(&self) -> MutexGuard<'_, Connection> {
        self.bd.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn leer(&self) -> RwLockReadGuard<'_, Indice> {
        self.indice.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn escribir(&self) -> RwLockWriteGuard<'_, Indice> {
        self.indice.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Trozos conocidos.
    pub fn len(&self) -> usize {
        self.leer().votos.len()
    }

    /// [(id, trama en que empieza)] de los trozos conocidos que suenan en estas huellas.
    pub fn buscar(&self, hashes: &[u32], frames: &[i32]) -> Vec<(i64, i32)> {
        const CERO: i64 = 1 << 30;
        let mut claves = Vec::new(); // (id << 32) + desfase
        {
            let indice = self.leer();
            let todas = &indice.huellas;
            for (&h, &trama) in hashes.iter().zip(frames) {
                let a = todas.partition_point(|x| x.0 < h);
                for &(_, f, id) in todas[a..].iter().take_while(|x| x.0 == h) {
                    claves.push((id << 32) + (trama as i64 - f as i64 + CERO));
                }
            }
        }
        claves.sort_unstable();
        let cuenta: Vec<(i64, usize)> = claves.chunk_by(|a, b| a == b).map(|g| (g[0], g.len())).collect();
        let mut mejor: Vec<(i64, usize, i32)> = Vec::new(); // (id, votos, trama), por id
        for (i, &(k, mut votos)) in cuenta.iter().enumerate() {
            // el desfase puede caer entre dos tramas
            if i > 0 && cuenta[i - 1].0 == k - 1 {
                votos += cuenta[i - 1].1;
            }
            if cuenta.get(i + 1).is_some_and(|x| x.0 == k + 1) {
                votos += cuenta[i + 1].1;
            }
            if votos < VOTOS {
                continue;
            }
            let (id, desfase) = (k >> 32, ((k & 0xFFFF_FFFF) - CERO) as i32);
            match mejor.last_mut() {
                Some(m) if m.0 == id => {
                    if votos > m.1 {
                        (m.1, m.2) = (votos, desfase);
                    }
                }
                _ => mejor.push((id, votos, desfase)),
            }
        }
        mejor.into_iter().map(|(id, _, f0)| (id, f0)).collect()
    }

    /// De 1 (siempre ha sido anuncio) a -1.
    pub fn valor(&self, id: i64) -> f64 {
        let [si, no] = self.leer().votos.get(&id).copied().unwrap_or([1, 1]);
        (si - no) as f64 / (si + no) as f64
    }

    pub fn votar(&self, id: i64, anuncio: bool, ahora: f64) -> Res<()> {
        let (si, no, fuera) = {
            let mut indice = self.escribir();
            let Some(v) = indice.votos.get_mut(&id) else { return Ok(()) };
            v[if anuncio { 0 } else { 1 }] += 1;
            let [si, no] = *v;
            let fuera = no > si + 1;
            if fuera {
                indice.quitar(&HashSet::from([id]));
            }
            (si, no, fuera)
        };
        if fuera {
            self.bd().execute("DELETE FROM trozo WHERE id=?", [id])?;
        } else {
            self.bd().execute("UPDATE trozo SET si=?,no=?,visto=? WHERE id=?", params![si, no, ahora, id])?;
        }
        Ok(())
    }

    /// Guarda trozos nuevos: (hashes, tramas desde el principio del trozo). Devuelve cuantos.
    pub fn aprender(&self, trozos: &[(Vec<u32>, Vec<i32>)], ahora: f64) -> Res<usize> {
        let (mut guardados, mut fallo) = (Vec::new(), None);
        for (h, f) in trozos {
            if h.len() < MIN_HUELLAS {
                continue;
            }
            let h: Vec<u8> = h.iter().flat_map(|x| x.to_le_bytes()).collect();
            let f: Vec<u8> = f.iter().flat_map(|&x| (x as u16).to_le_bytes()).collect();
            let bd = self.bd();
            // nace con dos votos: ya ha pasado por la decision del bloque entero
            let sql = "INSERT INTO trozo(id,si,no,visto,hashes,frames)
                       VALUES(max(?, (SELECT coalesce(max(id), 0) FROM trozo)) + 1, 2, 0, ?, ?, ?)";
            match bd.execute(sql, params![self.ultimo_id.load(SeqCst), ahora, h, f]) {
                Ok(_) => {
                    self.ultimo_id.store(bd.last_insert_rowid(), SeqCst);
                    guardados.push((bd.last_insert_rowid(), h, f));
                }
                Err(e) => {
                    fallo = Some(e);
                    break;
                }
            }
        }
        if !guardados.is_empty() {
            // se mezcla lo nuevo con lo que ya habia, sin releer la base entera
            let mut nuevas = Vec::new();
            let mut indice = self.escribir();
            for (id, h, f) in &guardados {
                indice.votos.insert(*id, [2, 0]);
                indice.anadir(*id, h, f, &mut nuevas);
            }
            nuevas.sort_by_key(|x| x.0);
            indice.huellas.append(&mut nuevas);
            indice.huellas.sort_by_key(|x| x.0); // dos tramos ya ordenados: cuesta lo que una mezcla
        }
        match fallo {
            Some(e) => Err(e.into()),
            None => Ok(guardados.len()),
        }
    }

    pub fn anotar_bloque(&self, ini: f64, fin: f64) -> Res<()> {
        self.bd().execute("INSERT INTO bloque VALUES(?,?)", [ini, fin])?;
        Ok(())
    }

    /// Bloques silenciados que acaban despues de `desde` (hora Unix), por orden.
    pub fn bloques(&self, desde: f64) -> Res<Vec<(f64, f64)>> {
        let bd = self.bd();
        let mut q = bd.prepare("SELECT ini,fin FROM bloque WHERE fin>? ORDER BY ini")?;
        let filas = q.query_map([desde], |f| Ok((f.get(0)?, f.get(1)?)))?;
        Ok(filas.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn trozo(base: u32) -> (Vec<u32>, Vec<i32>) {
        ((0..80).map(|i| base + i).collect(), (0..80).collect())
    }

    #[test]
    fn abre_una_base_escrita_como_la_de_python() {
        let ruta = std::env::temp_dir().join(format!("rb_memoria_{}.db", std::process::id()));
        let _ = std::fs::remove_file(&ruta);
        {
            let bd = Connection::open(&ruta).unwrap();
            bd.execute_batch(
                "PRAGMA journal_mode=WAL;
                 CREATE TABLE trozo(id INTEGER PRIMARY KEY, si INTEGER, no INTEGER, visto REAL, hashes BLOB, frames BLOB);
                 CREATE TABLE bloque(ini REAL, fin REAL);",
            )
            .unwrap();
            let (h, f) = trozo(1000);
            let h: Vec<u8> = h.iter().flat_map(|x| x.to_le_bytes()).collect();
            let f: Vec<u8> = f.iter().flat_map(|&x| (x as u16).to_le_bytes()).collect();
            let ahora = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
            bd.execute("INSERT INTO trozo VALUES(7,3,1,?,?,?)", params![ahora, h, f]).unwrap();
            bd.execute("INSERT INTO trozo VALUES(8,2,0,0,?,?)", params![h, f]).unwrap(); // caducado
            bd.execute("INSERT INTO bloque VALUES(100,130)", []).unwrap();
        }
        let m = Memoria::abrir(&ruta).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(m.valor(7), 0.5);
        let (h, f) = trozo(1000);
        let f: Vec<i32> = f.iter().map(|x| x + 500).collect();
        assert_eq!(m.buscar(&h, &f), vec![(7, 500)]);
        assert_eq!(m.bloques(0.0).unwrap(), vec![(100.0, 130.0)]);
        drop(m);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn vota_borra_del_indice_y_no_repite_id() {
        let m = Memoria::abrir(":memory:").unwrap();
        assert_eq!(m.aprender(&[trozo(0), trozo(5000), (vec![1], vec![0])], 1e9).unwrap(), 2);
        let (h, f) = trozo(5000);
        assert_eq!(m.buscar(&h, &f), vec![(2, 0)]);
        for _ in 0..4 {
            m.votar(2, false, 1e9).unwrap();
        }
        assert_eq!((m.len(), m.valor(2)), (1, 0.0));
        assert!(m.buscar(&h, &f).is_empty());
        assert_eq!(m.aprender(&[trozo(9000)], 1e9).unwrap(), 1); // era el id mas alto y SQLite lo repetiria
        let (h, f) = trozo(9000);
        assert_eq!(m.buscar(&h, &f), vec![(3, 0)]);
    }

    #[test]
    fn olvida_con_el_programa_en_marcha() {
        let m = Memoria::abrir(":memory:").unwrap();
        let ahora = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64();
        let dia = 86400.0;
        m.aprender(&[trozo(0)], ahora).unwrap();
        m.aprender(&[trozo(5000)], ahora + 30.0 * dia).unwrap();
        m.olvidar(ahora + 59.0 * dia).unwrap();
        assert_eq!(m.len(), 2);
        m.olvidar(ahora + 61.0 * dia).unwrap();
        let (h, f) = trozo(0);
        assert!(m.len() == 1 && m.buscar(&h, &f).is_empty());
        let (h, f) = trozo(5000);
        assert_eq!(m.buscar(&h, &f), vec![(2, 0)]);
    }
}
