//! Proveedores de la malla 3D (hoja de ruta V2, fase 2): reciben las imágenes del personaje y
//! devuelven un GLB local, que después pasa por `pipeline::from_ai_mesh`.
//!
//! - `Manual`: no envía nada. Abre la web del servicio en el navegador, el usuario sube las
//!   imágenes y descarga el GLB, y la app lo recoge de la carpeta de Descargas. Sirve con
//!   cualquier servicio, también con los que no tienen API.
//! - Con API: pendiente de que la fase 1 elija servicio. La clave irá en
//!   `~/.config/anime2waifu3d/` con permisos 600 y la app pedirá confirmación antes de enviar.
//!
//! La malla recibida se copia a `~/.local/share/anime2waifu3d/mallas/`, para poder rehacer el
//! rig sin pagar otra generación aunque se borre de Descargas.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// Un servicio de imagen a 3D con web.
pub struct Servicio {
    pub id: &'static str,
    pub nombre: &'static str,
    pub url: &'static str,
    /// Lo que conviene saber antes de usarlo (comprobado el 2026-11-27, ver
    /// `docs/investigacion.md` §6m).
    pub nota: &'static str,
}

pub const SERVICIOS: &[Servicio] = &[
    Servicio {
        id: "tripo",
        nombre: "Tripo",
        url: "https://www.tripo3d.ai/",
        nota: "200 créditos al mes gratis; lo gratuito es público y no comercial. Low poly y varias vistas, solo de pago.",
    },
    Servicio {
        id: "meshy",
        nombre: "Meshy",
        url: "https://www.meshy.ai/",
        nota: "100 créditos al mes gratis, con atribución. Varias imágenes. Su modo low poly se retiró el 30-10-2026.",
    },
    Servicio {
        id: "hunyuan",
        nombre: "Hunyuan3D",
        url: "https://3d.hunyuan.tencent.com/",
        nota: "20 generaciones al día gratis. Su licencia excluye la UE: comprueba las condiciones de la web.",
    },
    Servicio {
        id: "trellis",
        nombre: "TRELLIS.2 (Hugging Face)",
        url: "https://huggingface.co/spaces/microsoft/TRELLIS.2",
        nota: "Gratis y MIT, con cola y cuota de GPU compartida. A veces falla al exportar.",
    },
    Servicio {
        id: "rodin",
        nombre: "Rodin (Hyper3D)",
        url: "https://hyper3d.ai/",
        nota: "Generar es gratis; descargar cuesta (unos 1,50 $ por modelo) o requiere suscripción.",
    },
];

pub fn servicio(id: &str) -> Option<&'static Servicio> {
    SERVICIOS.iter().find(|s| s.id.eq_ignore_ascii_case(id))
}

/// Lo que se pide al servicio.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Opciones {
    pub low_poly: bool,
    /// Caras pedidas en low poly.
    pub caras: u32,
}

impl Default for Opciones {
    fn default() -> Self {
        Self { low_poly: false, caras: 10_000 }
    }
}

pub trait Proveedor: Send {
    /// El identificador que se guarda en el proyecto ("manual:tripo").
    fn id(&self) -> String;

    /// Consigue la malla de esas imágenes. Devuelve un GLB local. Comprueba `cancelar` a menudo.
    fn generar(&self, imagenes: &[PathBuf], opciones: &Opciones, progress: &dyn Fn(String), cancelar: &AtomicBool) -> Result<PathBuf>;
}

/// El servicio se usa a mano en el navegador; la app vigila la carpeta de Descargas.
pub struct Manual {
    pub servicio: &'static Servicio,
    pub descargas: PathBuf,
    pub abrir_navegador: bool,
    /// Tiempo máximo de espera.
    pub limite: Duration,
}

impl Manual {
    pub fn new(servicio: &'static Servicio) -> Self {
        Self { servicio, descargas: carpeta_descargas(), abrir_navegador: true, limite: Duration::from_secs(60 * 60) }
    }
}

impl Proveedor for Manual {
    fn id(&self) -> String {
        format!("manual:{}", self.servicio.id)
    }

    fn generar(&self, imagenes: &[PathBuf], opciones: &Opciones, progress: &dyn Fn(String), cancelar: &AtomicBool) -> Result<PathBuf> {
        anyhow::ensure!(self.descargas.is_dir(), "no existe la carpeta de descargas {}", self.descargas.display());
        let antes = listar(&self.descargas);
        progress(format!("1/2 {}: la app no envía nada; las imágenes las subes tú en la web.", self.servicio.nombre));
        if self.abrir_navegador {
            progress(format!("    abriendo {} en el navegador…", self.servicio.url));
            if let Err(error) = std::process::Command::new("xdg-open").arg(self.servicio.url).spawn() {
                progress(format!("    no se pudo abrir el navegador ({error}); abre la dirección a mano"));
            }
        }
        if imagenes.is_empty() {
            progress("    sube las imágenes del personaje".into());
        } else {
            progress("    sube estas imágenes (arrástralas desde el gestor de archivos):".into());
            for imagen in imagenes {
                progress(format!("      {}", imagen.display()));
            }
        }
        if opciones.low_poly {
            progress(format!("    si el servicio lo permite, pide low poly de unas {} caras", opciones.caras));
        }
        progress(format!("    descarga el modelo en GLB; vigilando {}…", self.descargas.display()));

        let inicio = Instant::now();
        // Tamaño de cada archivo nuevo en la vuelta anterior: se da por bajado cuando no cambia.
        let mut tamanos: HashMap<PathBuf, u64> = HashMap::new();
        loop {
            anyhow::ensure!(!cancelar.load(Ordering::Relaxed), "cancelado");
            anyhow::ensure!(inicio.elapsed() < self.limite, "no ha llegado ninguna malla en {} minutos", self.limite.as_secs() / 60);
            for (ruta, (tamano, fecha)) in listar(&self.descargas) {
                if !es_malla(&ruta) || antes.get(&ruta).is_some_and(|previo| previo.1 == fecha) {
                    continue;
                }
                if tamano == 0 || bajando(&ruta) || tamanos.insert(ruta.clone(), tamano) != Some(tamano) {
                    continue;
                }
                progress(format!("    ha llegado {} ({:.1} MB)", ruta.display(), tamano as f64 / 1e6));
                let guardada = guardar(&ruta, self.servicio.id)?;
                progress(format!("    copia guardada en {}", guardada.display()));
                return Ok(guardada);
            }
            std::thread::sleep(Duration::from_millis(700));
        }
    }
}

/// La carpeta de descargas del usuario (`xdg-user-dir DOWNLOAD`; en español suele ser
/// `~/Descargas`).
pub fn carpeta_descargas() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    if let Ok(salida) = std::process::Command::new("xdg-user-dir").arg("DOWNLOAD").output() {
        let ruta = PathBuf::from(String::from_utf8_lossy(&salida.stdout).trim());
        if salida.status.success() && ruta.is_dir() && ruta != home {
            return ruta;
        }
    }
    ["Descargas", "Downloads"].iter().map(|d| home.join(d)).find(|d| d.is_dir()).unwrap_or(home)
}

/// Donde la app guarda las mallas recibidas.
pub fn carpeta_mallas() -> PathBuf {
    let datos = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".local/share"));
    datos.join("anime2waifu3d/mallas")
}

/// Archivos de la carpeta con su tamaño y fecha.
fn listar(carpeta: &Path) -> HashMap<PathBuf, (u64, SystemTime)> {
    let Ok(entradas) = std::fs::read_dir(carpeta) else { return HashMap::new() };
    entradas
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| (e.path(), (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH))))
        })
        .collect()
}

fn extension(ruta: &Path) -> String {
    ruta.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
}

fn es_malla(ruta: &Path) -> bool {
    matches!(extension(ruta).as_str(), "glb" | "gltf" | "vrm" | "zip")
}

/// El navegador aún lo está escribiendo (Firefox deja un `.part` al lado; Chrome escribe en
/// `.crdownload` y renombra al acabar).
fn bajando(ruta: &Path) -> bool {
    ["part", "crdownload"].iter().any(|ext| {
        let mut otro = ruta.as_os_str().to_owned();
        otro.push(format!(".{ext}"));
        Path::new(&otro).exists()
    })
}

/// Copia la malla a `carpeta_mallas()`. De un `.zip` saca el primer GLB (con `unzip`). Un
/// `.gltf` con archivos aparte no se puede copiar solo: se usa donde está.
fn guardar(ruta: &Path, servicio: &str) -> Result<PathBuf> {
    let carpeta = carpeta_mallas();
    std::fs::create_dir_all(&carpeta).with_context(|| format!("no se pudo crear {}", carpeta.display()))?;
    let segundos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let nombre = ruta.file_stem().and_then(|s| s.to_str()).unwrap_or("malla");
    match extension(ruta).as_str() {
        "gltf" => Ok(ruta.to_path_buf()),
        "zip" => {
            let destino = carpeta.join(format!("{segundos}-{servicio}-{nombre}"));
            std::fs::create_dir_all(&destino)?;
            let estado = std::process::Command::new("unzip")
                .args(["-o", "-q"])
                .arg(ruta)
                .arg("-d")
                .arg(&destino)
                .status()
                .context("hace falta `unzip` para abrir el .zip (sudo dnf install unzip)")?;
            anyhow::ensure!(estado.success(), "unzip no pudo abrir {}", ruta.display());
            buscar_glb(&destino).with_context(|| format!("{} no tiene ningún .glb ni .gltf dentro", ruta.display()))
        }
        ext => {
            let destino = carpeta.join(format!("{segundos}-{servicio}-{nombre}.{ext}"));
            std::fs::copy(ruta, &destino).with_context(|| format!("no se pudo copiar a {}", destino.display()))?;
            Ok(destino)
        }
    }
}

fn buscar_glb(carpeta: &Path) -> Option<PathBuf> {
    let mut pendientes = vec![carpeta.to_path_buf()];
    while let Some(actual) = pendientes.pop() {
        for entrada in std::fs::read_dir(&actual).ok()?.flatten() {
            let ruta = entrada.path();
            if ruta.is_dir() {
                pendientes.push(ruta);
            } else if matches!(extension(&ruta).as_str(), "glb" | "gltf" | "vrm") {
                return Some(ruta);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// El proveedor manual espera a que aparezca un GLB nuevo y completo, e ignora lo que ya
    /// estaba y lo que se está bajando.
    #[test]
    fn manual_recoge_la_descarga() {
        let base = std::env::temp_dir().join(format!("a2w-proveedor-{}", std::process::id()));
        let descargas = base.join("descargas");
        std::fs::create_dir_all(&descargas).unwrap();
        std::env::set_var("XDG_DATA_HOME", base.join("datos"));
        std::fs::write(descargas.join("viejo.glb"), b"viejo").unwrap();
        let proveedor = Manual { servicio: servicio("tripo").unwrap(), descargas: descargas.clone(), abrir_navegador: false, limite: Duration::from_secs(20) };
        let escritor = {
            let descargas = descargas.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(500));
                std::fs::write(descargas.join("nuevo.glb.part"), b"").unwrap();
                std::fs::write(descargas.join("nuevo.glb"), b"a medias").unwrap();
                std::thread::sleep(Duration::from_millis(1500));
                std::fs::write(descargas.join("nuevo.glb"), b"malla completa").unwrap();
                std::fs::remove_file(descargas.join("nuevo.glb.part")).unwrap();
            })
        };
        let cancelar = AtomicBool::new(false);
        let ruta = proveedor.generar(&[], &Opciones::default(), &|_| {}, &cancelar).unwrap();
        escritor.join().unwrap();
        assert_eq!(std::fs::read(&ruta).unwrap(), b"malla completa");
        assert!(ruta.starts_with(base.join("datos/anime2waifu3d/mallas")));
        cancelar.store(true, Ordering::Relaxed);
        assert!(proveedor.generar(&[], &Opciones::default(), &|_| {}, &cancelar).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
