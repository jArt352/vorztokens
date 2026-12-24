//! De dónde salen los datos.
//!
//! Los límites los dan los programas oficiales de cada servicio, con la sesión que ya tengan
//! iniciada: `claude -p /usage`, `codex app-server`, `agy -p /usage` (Gemini) y `opencode stats`.
//! Ninguna de estas consultas gasta uso.
//! Aquí no se leen claves ni contraseñas.
//!
//! Los tokens de hoy se suman de los registros que esos programas guardan en este equipo.

use crate::datos;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SIN_CONSOLA: u32 = 0x0800_0000;
const TOKENS_CADA: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cual {
    Claude,
    ChatGpt,
    Gemini,
    OpenCode,
}

pub const TODOS: [Cual; 4] = [Cual::Claude, Cual::ChatGpt, Cual::Gemini, Cual::OpenCode];

impl Cual {
    /// Cada cuánto se le pregunta, en segundos, mientras está a la vista. Los programas de Gemini
    /// y OpenCode tardan más en arrancar, y sus datos cambian más despacio.
    pub fn cada(self) -> i64 {
        match self {
            Cual::Claude | Cual::ChatGpt => 5 * 60,
            Cual::Gemini | Cual::OpenCode => 15 * 60,
        }
    }

    pub fn instalado(self) -> bool {
        programa(self).is_some()
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Limite {
    pub nombre: String,
    /// Lo mismo, para cuando hay poco sitio.
    pub corto: String,
    pub usado: f32,
    /// Cuándo se renueva, en segundos desde 1970.
    pub renueva: Option<i64>,
}

impl Limite {
    /// Pasada la hora de renovarse, vuelve a estar entero aunque aún no se haya preguntado.
    pub fn ahora(&self, t: i64) -> f32 {
        if self.renueva.is_some_and(|r| r <= t) { 0.0 } else { self.usado }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub enum Fallo {
    #[default]
    Ninguno,
    NoInstalado,
    SinSesion,
    NoResponde,
}

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Servicio {
    pub limites: Vec<Limite>,
    pub plan: String,
    /// De cuándo son los límites.
    pub visto: i64,
    pub fallo: Fallo,
    #[serde(skip)]
    pub tokens: Option<u64>,
    /// Lo gastado hoy, en dólares, si el programa lo dice.
    #[serde(skip)]
    pub coste: Option<f64>,
    #[serde(skip)]
    pub preguntando: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Uso {
    pub claude: Servicio,
    pub chatgpt: Servicio,
    pub gemini: Servicio,
    pub opencode: Servicio,
}

impl Uso {
    pub fn de(&self, c: Cual) -> &Servicio {
        match c {
            Cual::Claude => &self.claude,
            Cual::ChatGpt => &self.chatgpt,
            Cual::Gemini => &self.gemini,
            Cual::OpenCode => &self.opencode,
        }
    }

    fn de_mut(&mut self, c: Cual) -> &mut Servicio {
        match c {
            Cual::Claude => &mut self.claude,
            Cual::ChatGpt => &mut self.chatgpt,
            Cual::Gemini => &mut self.gemini,
            Cual::OpenCode => &mut self.opencode,
        }
    }
}

// ---------------------------------------------------------------- horas

pub fn ahora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Días desde 1970 de una fecha.
fn dias(a: i64, m: i64, d: i64) -> i64 {
    let a = if m <= 2 { a - 1 } else { a };
    let era = a.div_euclid(400);
    let ae = a - era * 400;
    let da = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + ae * 365 + ae / 4 - ae / 100 + da - 719_468
}

/// (año, mes, día) de los días desde 1970.
fn fecha(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let de = z - era * 146_097;
    let ae = (de - de / 1460 + de / 36_524 - de / 146_096) / 365;
    let da = de - (365 * ae + ae / 4 - ae / 100);
    let mp = (5 * da + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (ae + era * 400 + (m <= 2) as i64, m, da - (153 * mp + 2) / 5 + 1)
}

/// Lo que hay que sumar a la hora universal para tener la de aquí en ese momento.
fn desfase(t: i64) -> i64 {
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let (d, s) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let (a, m, dia) = fecha(d);
    let u = SYSTEMTIME { wYear: a as u16, wMonth: m as u16, wDay: dia as u16, wHour: (s / 3600) as u16, wMinute: (s / 60 % 60) as u16, wSecond: (s % 60) as u16, ..Default::default() };
    let mut l = SYSTEMTIME::default();
    if unsafe { SystemTimeToTzSpecificLocalTime(None, &u, &mut l) }.is_err() {
        return 0;
    }
    dias(l.wYear as i64, l.wMonth as i64, l.wDay as i64) * 86_400 + l.wHour as i64 * 3600 + l.wMinute as i64 * 60 + l.wSecond as i64 - t
}

/// Segundos «de reloj de pared» de aquí a hora universal.
fn de_local(l: i64) -> i64 {
    l - desfase(l - desfase(l))
}

/// (hora, minuto, días que faltan) en hora local.
pub fn hora_local(t: i64) -> (i64, i64, i64) {
    let l = t + desfase(t);
    let hoy = ahora();
    ((l.rem_euclid(86_400)) / 3600, l.rem_euclid(3600) / 60, l.div_euclid(86_400) - (hoy + desfase(hoy)).div_euclid(86_400))
}

/// 0 = lunes.
pub fn dia_semana(t: i64) -> usize {
    ((t + desfase(t)).div_euclid(86_400) + 3).rem_euclid(7) as usize
}

fn medianoche() -> i64 {
    let t = ahora();
    de_local((t + desfase(t)).div_euclid(86_400) * 86_400)
}

/// `2026-12-23T18:32:25.722Z`
fn iso(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    Some(dias(n(0, 4)?, n(5, 7)?, n(8, 10)?) * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}

/// `Dec 23, 5:10pm` o `5:10pm`, en hora local. Es la próxima vez que toque.
fn renueva(s: &str, t: i64) -> Option<i64> {
    const MESES: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let s = s.trim().to_lowercase();
    let (dia, hora) = match s.rsplit_once(", ") {
        Some((d, h)) => (Some(d.to_string()), h.to_string()),
        None => (None, s.clone()),
    };
    let tarde = hora.ends_with("pm");
    let h = hora.strip_suffix("pm").or_else(|| hora.strip_suffix("am"))?.trim();
    let (h, m) = h.split_once(':').unwrap_or((h, "0"));
    let seg = (h.parse::<i64>().ok()? % 12 + if tarde { 12 } else { 0 }) * 3600 + m.parse::<i64>().ok()? * 60;
    let hoy = (t + desfase(t)).div_euclid(86_400);
    let Some(d) = dia else {
        let r = de_local(hoy * 86_400 + seg);
        return Some(if r < t { de_local((hoy + 1) * 86_400 + seg) } else { r });
    };
    let mut p = d.split_whitespace();
    let mes = p.next()?;
    let mes = MESES.iter().position(|x| mes.starts_with(x))? as i64 + 1;
    let num: i64 = p.next()?.trim_end_matches(',').parse().ok()?;
    let a = fecha(hoy).0;
    // En diciembre, «Jan 2» es del año que viene.
    [a, a + 1].into_iter().map(|a| de_local(dias(a, mes, num) * 86_400 + seg)).find(|r| *r > t - 180 * 86_400)
}

// ---------------------------------------------------------------- programas

fn var(n: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(n).unwrap_or_default())
}

fn en_path(nombre: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(nombre)).find(|p| p.is_file())
}

fn programa(c: Cual) -> Option<PathBuf> {
    let npm = |n: &str| Some(var("APPDATA").join("npm").join(n)).filter(|p| p.is_file());
    match c {
        Cual::Claude => Some(var("USERPROFILE").join(r".local\bin\claude.exe"))
            .filter(|p| p.is_file())
            .or_else(|| en_path("claude.exe"))
            .or_else(|| npm("claude.cmd")),
        Cual::ChatGpt => {
            // La app de escritorio guarda cada versión en su carpeta: la más nueva.
            let d = std::fs::read_dir(var("LOCALAPPDATA").join(r"OpenAI\Codex\bin")).into_iter().flatten().flatten();
            d.map(|e| e.path().join("codex.exe"))
                .filter(|p| p.is_file())
                .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
                .or_else(|| en_path("codex.exe"))
                .or_else(|| npm("codex.cmd"))
        }
        Cual::Gemini => Some(var("LOCALAPPDATA").join(r"agy\bin\agy.exe")).filter(|p| p.is_file()).or_else(|| en_path("agy.exe")),
        Cual::OpenCode => npm(r"node_modules\opencode-ai\node_modules\opencode-windows-x64\bin\opencode.exe")
            .or_else(|| Some(var("USERPROFILE").join(r".opencode\bin\opencode.exe")).filter(|p| p.is_file()))
            .or_else(|| en_path("opencode.exe"))
            .or_else(|| npm("opencode.cmd")),
    }
}

/// Lo termina al acabar o si tarda demasiado.
struct Vigilado(Arc<Mutex<Child>>);

impl Vigilado {
    fn nuevo(h: Child, max: Duration) -> Self {
        let h = Arc::new(Mutex::new(h));
        let v = h.clone();
        std::thread::spawn(move || {
            let fin = Instant::now() + max;
            while Instant::now() < fin {
                std::thread::sleep(Duration::from_millis(200));
                if Arc::strong_count(&v) == 1 || !matches!(v.lock().unwrap().try_wait(), Ok(None)) {
                    return;
                }
            }
            let _ = v.lock().unwrap().kill();
        });
        Vigilado(h)
    }
}

impl Drop for Vigilado {
    fn drop(&mut self) {
        if let Ok(mut h) = self.0.lock() {
            let _ = h.kill();
            let _ = h.wait();
        }
    }
}

#[derive(Default, Debug)]
struct Respuesta {
    limites: Vec<Limite>,
    plan: String,
    tokens: Option<u64>,
    coste: Option<f64>,
}

/// Lo que escribe un programa, sin ventana y con un tope de tiempo.
fn salida(orden: &mut Command, max: u64) -> Result<String, Fallo> {
    let mut h = orden
        .current_dir(datos())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(SIN_CONSOLA)
        .spawn()
        .map_err(|_| Fallo::NoResponde)?;
    let sale = h.stdout.take();
    let _v = Vigilado::nuevo(h, Duration::from_secs(max));
    let mut b = vec![];
    let _ = sale.ok_or(Fallo::NoResponde)?.read_to_end(&mut b);
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// Por qué no ha dado límites, según lo que ha contestado.
fn motivo(texto: &str) -> Fallo {
    let b = texto.to_lowercase();
    if ["login", "log in", "logged", "sign in", "signed", "authenticat"].iter().any(|x| b.contains(x)) { Fallo::SinSesion } else { Fallo::NoResponde }
}

fn preguntar(c: Cual) -> Result<Respuesta, Fallo> {
    let exe = programa(c).ok_or(Fallo::NoInstalado)?;
    match c {
        Cual::Claude => preguntar_claude(&exe),
        Cual::ChatGpt => preguntar_chatgpt(&exe),
        Cual::Gemini => preguntar_gemini(&exe),
        Cual::OpenCode => preguntar_opencode(&exe),
    }
}

fn preguntar_claude(exe: &Path) -> Result<Respuesta, Fallo> {
    // Sin sus complementos ni guardar la conversación: solo la orden que enseña el uso.
    let t = salida(
        Command::new(exe)
            .args(["-p", "/usage", "--output-format", "json", "--no-session-persistence", "--strict-mcp-config", "--setting-sources", ""])
            .env_remove("ANTHROPIC_API_KEY") // con clave de API no habría límites del plan que enseñar
            .env_remove("CLAUDECODE"),
        45,
    )?;
    let v: Value = serde_json::from_str(t.trim()).map_err(|_| Fallo::NoResponde)?;
    let texto = v["result"].as_str().unwrap_or("");
    let limites = leer_claude(texto, ahora());
    if limites.is_empty() { Err(motivo(texto)) } else { Ok(Respuesta { limites, ..Default::default() }) }
}

/// Gemini se consulta con Antigravity, el programa de Google que lleva los límites de sus planes.
fn preguntar_gemini(exe: &Path) -> Result<Respuesta, Fallo> {
    let t = salida(Command::new(exe).args(["-p", "/usage", "--output-format", "json"]).env_remove("GEMINI_API_KEY").env("AGY_CLI_DISABLE_AUTO_UPDATE", "true"), 60)?;
    let limites = serde_json::from_str::<Value>(t.trim()).map(|v| leer_gemini(&v["command"]["data"])).unwrap_or_default();
    if limites.is_empty() { Err(motivo(&t)) } else { Ok(Respuesta { limites, ..Default::default() }) }
}

/// Grupos de modelos que comparten límite, cada uno con lo que le queda (de 0 a 1).
fn leer_gemini(d: &Value) -> Vec<Limite> {
    let mut v = vec![];
    for g in d["groups"].as_array().into_iter().flatten() {
        let grupo = g["name"].as_str().unwrap_or("").trim_end_matches(" Models").trim();
        for b in g["buckets"].as_array().into_iter().flatten() {
            let renueva = b["reset_time"].as_str().and_then(iso);
            // Los ceros a veces no se escriben: sin cifra pero con fecha, no queda nada.
            let Some(queda) = b["remaining_fraction"].as_f64().or(renueva.map(|_| 0.0)) else { continue };
            let que = format!("{} {}", b["window"].as_str().unwrap_or(""), b["name"].as_str().unwrap_or("")).to_lowercase();
            let (nombre, corto) = if que.contains("week") {
                ("Semana", "Sem")
            } else if que.contains("hour") || que.contains("5h") {
                ("5 horas", "5 h")
            } else if que.contains("day") || que.contains("daily") {
                ("Día", "Día")
            } else {
                ("Límite", "Lím")
            };
            // El grupo solo se nombra si no es el de Gemini (con Antigravity hay también otros).
            let (nombre, corto) = if grupo.is_empty() || grupo.starts_with("Gemini") {
                (nombre.to_string(), corto.to_string())
            } else {
                (format!("{nombre} · {grupo}"), grupo.split_whitespace().next().unwrap_or(corto).to_string())
            };
            v.push(Limite { nombre, corto, usado: ((1.0 - queda) * 100.0).clamp(0.0, 100.0) as f32, renueva });
        }
    }
    v
}

/// OpenCode no tiene límite propio (depende de la IA que use): da los tokens y el gasto de hoy.
fn preguntar_opencode(exe: &Path) -> Result<Respuesta, Fallo> {
    leer_opencode(&salida(Command::new(exe).args(["stats", "--days", "0"]), 45)?).ok_or(Fallo::NoResponde)
}

/// `│Input            8.9M │`
fn leer_opencode(texto: &str) -> Option<Respuesta> {
    let dato = |k: &str| {
        let l = texto.lines().find_map(|l| l.trim().trim_matches('│').trim().strip_prefix(k))?;
        let l = l.trim().trim_start_matches('$').replace(',', "");
        let (n, por) = match l.chars().last()? {
            'K' => (&l[..l.len() - 1], 1e3),
            'M' => (&l[..l.len() - 1], 1e6),
            'B' => (&l[..l.len() - 1], 1e9),
            _ => (l.as_str(), 1.0),
        };
        Some(n.parse::<f64>().ok()? * por)
    };
    let tokens = dato("Input")? + dato("Output")? + dato("Cache Write").unwrap_or(0.0);
    Some(Respuesta { tokens: Some(tokens.round() as u64), coste: dato("Total Cost"), ..Default::default() })
}

/// `Current week (all models): 7% used · day 1 of 7 · resets Dec 29, 9pm (Europe/Madrid)`
fn leer_claude(texto: &str, t: i64) -> Vec<Limite> {
    texto
        .lines()
        .filter_map(|l| {
            let (que, resto) = l.trim().strip_prefix("Current ")?.split_once(": ")?;
            let usado: f32 = resto.split_once("% used")?.0.trim().parse().ok()?;
            let r = resto.split_once("resets ").and_then(|(_, r)| renueva(r.split(" (").next()?, t));
            let modelo = que.split_once('(').map(|m| m.1.trim_end_matches(')')).filter(|m| *m != "all models");
            let (nombre, corto) = match (que.starts_with("session"), modelo) {
                (true, _) => ("5 horas".to_string(), "5 h".to_string()),
                (_, None) => ("Semana".into(), "Sem".into()),
                (_, Some(m)) => (format!("Semana · {m}"), m.to_string()),
            };
            Some(Limite { nombre, corto, usado, renueva: r })
        })
        .collect()
}

fn preguntar_chatgpt(exe: &Path) -> Result<Respuesta, Fallo> {
    let mut h = Command::new(exe)
        .arg("app-server")
        .current_dir(datos())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(SIN_CONSOLA)
        .spawn()
        .map_err(|_| Fallo::NoResponde)?;
    let (entra, sale) = (h.stdin.take(), h.stdout.take());
    let _v = Vigilado::nuevo(h, Duration::from_secs(30));
    let (mut entra, sale) = (entra.ok_or(Fallo::NoResponde)?, sale.ok_or(Fallo::NoResponde)?);
    let mut di = |v: Value| writeln!(entra, "{v}").and_then(|_| entra.flush()).map_err(|_| Fallo::NoResponde);
    di(serde_json::json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "vorztokens", "title": "VorzTokens", "version": env!("CARGO_PKG_VERSION")}}}))?;
    for l in BufReader::new(sale).lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
        match v["id"].as_i64() {
            Some(1) => {
                di(serde_json::json!({"method": "initialized"}))?;
                di(serde_json::json!({"id": 2, "method": "account/rateLimits/read"}))?;
            }
            Some(2) => {
                let r = &v["result"]["rateLimits"];
                let l = leer_chatgpt(r, "usedPercent", "windowDurationMins", "resetsAt");
                if l.is_empty() {
                    let e = v["error"]["message"].as_str().unwrap_or("").to_lowercase();
                    return Err(if e.contains("auth") || e.contains("log") { Fallo::SinSesion } else { Fallo::NoResponde });
                }
                return Ok(Respuesta { limites: l, plan: r["planType"].as_str().unwrap_or("").to_string(), ..Default::default() });
            }
            _ => {}
        }
    }
    Err(Fallo::NoResponde)
}

fn leer_chatgpt(r: &Value, usado: &str, ventana: &str, renueva: &str) -> Vec<Limite> {
    ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let l = &r[*k];
            let min = l[ventana].as_i64().unwrap_or(0);
            let (nombre, corto) = match min {
                10_080 => ("Semana".to_string(), "Sem".to_string()),
                m if m >= 1440 => (format!("{} días", m / 1440), format!("{} d", m / 1440)),
                m if m >= 60 => (format!("{} horas", m / 60), format!("{} h", m / 60)),
                _ => ("Límite".into(), "Lím".into()),
            };
            Some(Limite { nombre, corto, usado: l[usado].as_f64()? as f32, renueva: l[renueva].as_i64() })
        })
        .collect()
}

// ---------------------------------------------------------------- tokens de hoy

/// Lleva la cuenta de los tokens nuevos de hoy (entrada sin repetir y salida; no lo que se relee
/// de la memoria caché, que son muchísimos más y casi no cuentan).
#[derive(Default)]
struct Cuenta {
    desde: i64,
    /// Hasta dónde se ha leído cada registro.
    leido: HashMap<PathBuf, u64>,
    /// Lo apuntado de cada respuesta: una misma sale varias veces en los registros de Claude.
    vistos: HashMap<String, u64>,
    /// Último total de cada sesión de Codex.
    totales: HashMap<PathBuf, u64>,
    suma: u64,
    /// Últimos límites que dejó escritos Codex, y de cuándo son.
    limites: Option<(i64, Vec<Limite>, String)>,
}

fn registros(d: &Path, desde: i64, v: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let Ok(m) = e.metadata() else { continue };
        let p = e.path();
        if m.is_dir() {
            registros(&p, desde, v);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            if t >= desde {
                v.push(p);
            }
        }
    }
}

/// Desde dónde leer un registro para no recorrerlo entero: pueden pesar cientos de megas, y lo
/// de hoy está al final.
fn arranque(f: &mut File, desde: i64) -> std::io::Result<u64> {
    const BLOQUE: u64 = 4 << 20;
    const CLAVE: &[u8] = b"\"timestamp\":\"";
    let mut pos = f.metadata()?.len();
    let mut b = vec![];
    while pos > 0 {
        let ini = pos.saturating_sub(BLOQUE);
        f.seek(SeekFrom::Start(ini))?;
        b.clear();
        Read::by_ref(f).take(pos - ini).read_to_end(&mut b)?;
        let ultima = b
            .windows(CLAVE.len())
            .enumerate()
            .filter(|(_, w)| *w == CLAVE)
            .filter_map(|(i, _)| iso(std::str::from_utf8(b.get(i + CLAVE.len()..i + CLAVE.len() + 19)?).ok()?))
            .max();
        if ultima.is_some_and(|t| t < desde) {
            return Ok(ini);
        }
        pos = ini;
    }
    Ok(0)
}

impl Cuenta {
    fn al_dia(&mut self, c: Cual) -> u64 {
        let hoy = medianoche();
        if hoy != self.desde {
            *self = Cuenta { desde: hoy, limites: self.limites.take(), ..Default::default() };
        }
        let casa = var("USERPROFILE");
        let de = |v: &str, por_defecto: &str| std::env::var_os(v).map_or_else(|| casa.join(por_defecto), PathBuf::from);
        let carpeta = match c {
            Cual::Claude => de("CLAUDE_CONFIG_DIR", ".claude").join("projects"),
            Cual::ChatGpt => de("CODEX_HOME", ".codex").join("sessions"),
            Cual::Gemini => casa.join(r".gemini\tmp"),
            Cual::OpenCode => return 0, // los da él mismo
        };
        let mut v = vec![];
        registros(&carpeta, hoy, &mut v);
        for p in v {
            let _ = self.leer(&p, c);
        }
        self.suma
    }

    fn leer(&mut self, p: &Path, c: Cual) -> std::io::Result<()> {
        let mut f = File::open(p)?;
        let largo = f.metadata()?.len();
        let mut pos = match self.leido.get(p) {
            Some(n) if *n <= largo => *n,
            _ => arranque(&mut f, self.desde)?,
        };
        f.seek(SeekFrom::Start(pos))?;
        let mut r = BufReader::with_capacity(1 << 20, f);
        let mut l = vec![];
        loop {
            l.clear();
            let n = r.read_until(b'\n', &mut l)?;
            // La última línea puede estar a medio escribir: se queda para la próxima vez.
            if n == 0 || l.last() != Some(&b'\n') {
                break;
            }
            pos += n as u64;
            self.linea(&l, p, c);
        }
        self.leido.insert(p.to_path_buf(), pos);
        Ok(())
    }

    fn linea(&mut self, l: &[u8], p: &Path, c: Cual) {
        let clave: &[u8] = match c {
            Cual::Claude => b"\"usage\"",
            Cual::ChatGpt => b"\"token_count\"",
            _ => b"\"tokens\"",
        };
        if !l.windows(clave.len()).any(|w| w == clave) {
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(l) else { return };
        let Some(t) = v["timestamp"].as_str().and_then(iso) else { return };
        let n = |v: &Value, k: &str| v[k].as_u64().unwrap_or(0);
        match c {
            Cual::OpenCode => {}
            Cual::Claude | Cual::Gemini => {
                let (m, u) = if c == Cual::Claude { (&v["message"], &v["message"]["usage"]) } else { (&v, &v["tokens"]) };
                let Some(id) = m["id"].as_str().filter(|_| u.is_object() && t >= self.desde) else { return };
                let total = if c == Cual::Claude {
                    n(u, "input_tokens") + n(u, "cache_creation_input_tokens") + n(u, "output_tokens")
                } else {
                    n(u, "input").saturating_sub(n(u, "cached")) + n(u, "output") + n(u, "thoughts")
                };
                let antes = self.vistos.entry(id.to_string()).or_default();
                self.suma += total.saturating_sub(*antes);
                *antes = total.max(*antes);
            }
            Cual::ChatGpt => {
                let q = &v["payload"];
                if q["type"] != "token_count" {
                    return;
                }
                let r = &q["rate_limits"];
                let lim = leer_chatgpt(r, "used_percent", "window_minutes", "resets_at");
                if !lim.is_empty() && self.limites.as_ref().is_none_or(|x| x.0 <= t) {
                    self.limites = Some((t, lim, r["plan_type"].as_str().unwrap_or("").to_string()));
                }
                let u = &q["info"]["total_token_usage"];
                if u.is_object() {
                    let total = n(u, "input_tokens").saturating_sub(n(u, "cached_input_tokens")) + n(u, "output_tokens");
                    let antes = self.totales.insert(p.to_path_buf(), total).unwrap_or(0);
                    if t >= self.desde {
                        self.suma += if total >= antes { total - antes } else { total };
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- en segundo plano

pub struct Lector {
    uso: Arc<Mutex<Uso>>,
    avisos: Vec<(Cual, Sender<Aviso>)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Aviso {
    /// Está a la vista, o no: escondido no se pregunta nada.
    Visible(bool),
    Ya,
}

fn archivo() -> PathBuf {
    datos().join("ultimo.json")
}

impl Lector {
    pub fn nuevo(avisar: impl Fn() + Clone + Send + 'static, demo: bool) -> Self {
        if demo {
            return Lector { uso: Arc::new(Mutex::new(inventado())), avisos: vec![] };
        }
        let uso: Uso = std::fs::read_to_string(archivo()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let uso = Arc::new(Mutex::new(uso));
        let mut avisos = vec![];
        for c in TODOS {
            let (tx, rx) = channel();
            let (u, a) = (uso.clone(), avisar.clone());
            std::thread::spawn(move || limites(c, u, rx, a));
            avisos.push((c, tx));
            if c != Cual::OpenCode {
                // Los tokens, por separado: sumar los de un día largo lleva su tiempo.
                let (tx, rx) = channel();
                let (u, a) = (uso.clone(), avisar.clone());
                std::thread::spawn(move || tokens(c, u, rx, a));
                avisos.push((c, tx));
            }
        }
        Lector { uso, avisos }
    }

    pub fn uso(&self) -> Uso {
        self.uso.lock().unwrap().clone()
    }

    /// Los que están a la vista: a los demás no se les pregunta nada.
    pub fn visibles(&self, v: &[Cual]) {
        for (c, t) in &self.avisos {
            let _ = t.send(Aviso::Visible(v.contains(c)));
        }
    }

    pub fn actualizar(&self) {
        for (_, t) in &self.avisos {
            let _ = t.send(Aviso::Ya);
        }
    }
}

/// Espera a que toque. Devuelve si es ahora; `None`: se ha cerrado el programa.
fn esperar(rx: &Receiver<Aviso>, visible: &mut bool, espera: Duration) -> Option<bool> {
    let a = if *visible { rx.recv_timeout(espera) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
    match a {
        Ok(Aviso::Visible(v)) => {
            *visible = v;
            Some(false)
        }
        Ok(Aviso::Ya) => {
            // Varias pulsaciones seguidas son una.
            while let Ok(a) = rx.try_recv() {
                if let Aviso::Visible(v) = a {
                    *visible = v;
                }
            }
            Some(true)
        }
        Err(RecvTimeoutError::Timeout) => Some(true),
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

fn limites(c: Cual, uso: Arc<Mutex<Uso>>, rx: Receiver<Aviso>, avisar: impl Fn()) {
    let mut visible = false;
    // El panel se cierra cuando está escondido: al volver, lo de hace un momento sigue valiendo.
    let mut ultima = Some(uso.lock().unwrap().de_mut(c)).filter(|s| s.fallo == Fallo::Ninguno && !s.limites.is_empty()).map_or(0, |s| s.visto);
    let mut seguidos = 0;
    loop {
        // Si no responde se insiste antes, pero cada vez menos.
        let cada = if seguidos == 0 { c.cada() } else { (8 << seguidos.min(6)).min(c.cada()) };
        let falta = (ultima + cada - ahora()).clamp(0, cada);
        let Some(ya) = esperar(&rx, &mut visible, Duration::from_secs(falta as u64)) else { return };
        if !visible || (!ya && ahora() < ultima + cada) {
            continue;
        }
        uso.lock().unwrap().de_mut(c).preguntando = true;
        avisar();
        let mut r = preguntar(c);
        ultima = ahora();
        let mut visto = ultima;
        if let (Err(_), Cual::ChatGpt) = (&r, c) {
            // Sin respuesta, lo último que Codex dejó escrito.
            let mut k = Cuenta { desde: ultima - 8 * 86_400, ..Default::default() };
            let mut v = vec![];
            registros(&var("USERPROFILE").join(r".codex\sessions"), k.desde, &mut v);
            v.sort_by_key(|p| std::cmp::Reverse(p.metadata().and_then(|m| m.modified()).ok()));
            for p in v.iter().take(3) {
                let _ = k.leer(p, c);
            }
            if let Some((t, l, plan)) = k.limites {
                visto = t;
                r = Ok(Respuesta { limites: l, plan, ..Default::default() });
            }
        }
        seguidos = if r.is_ok() { 0 } else { seguidos + 1 };
        let mut u = uso.lock().unwrap();
        let s = u.de_mut(c);
        s.preguntando = false;
        match r {
            Ok(r) => {
                (s.limites, s.plan, s.visto, s.fallo) = (r.limites, r.plan, visto, Fallo::Ninguno);
                s.coste = r.coste;
                s.tokens = r.tokens.or(s.tokens);
            }
            Err(f) => s.fallo = f,
        }
        if let Ok(t) = serde_json::to_string_pretty(&*u) {
            let _ = std::fs::write(archivo(), t);
        }
        drop(u);
        avisar();
    }
}

fn tokens(c: Cual, uso: Arc<Mutex<Uso>>, rx: Receiver<Aviso>, avisar: impl Fn()) {
    let mut visible = false;
    let mut cuenta = Cuenta::default();
    let mut ultima: Option<Instant> = None;
    loop {
        let falta = ultima.map_or(Duration::ZERO, |t| TOKENS_CADA.saturating_sub(t.elapsed()));
        let Some(ya) = esperar(&rx, &mut visible, falta) else { return };
        if !visible || (!ya && ultima.is_some_and(|t| t.elapsed() < TOKENS_CADA)) {
            continue;
        }
        let n = cuenta.al_dia(c);
        ultima = Some(Instant::now());
        uso.lock().unwrap().de_mut(c).tokens = Some(n);
        avisar();
    }
}

fn inventado() -> Uso {
    let t = ahora();
    let l = |n: &str, c: &str, u: f32, s: i64| Limite { nombre: n.into(), corto: c.into(), usado: u, renueva: Some(t + s) };
    Uso {
        claude: Servicio { limites: vec![l("5 horas", "5 h", 42.0, 7500), l("Semana", "Sem", 78.0, 260_000)], visto: t, tokens: Some(1_240_000), ..Default::default() },
        chatgpt: Servicio { limites: vec![l("5 horas", "5 h", 93.0, 2700), l("Semana", "Sem", 31.0, 400_000)], plan: "plus".into(), visto: t, tokens: Some(86_300), ..Default::default() },
        gemini: Servicio { limites: vec![l("Semana", "Sem", 18.0, 500_000)], visto: t, tokens: Some(0), ..Default::default() },
        opencode: Servicio { visto: t, tokens: Some(312_000), coste: Some(0.42), ..Default::default() },
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn fechas() {
        assert_eq!(dias(1970, 1, 1), 0);
        assert_eq!(dias(2026, 12, 23), 20_810);
        for z in [-1, 0, 59, 60, 11_016, 20_810, 20_819, 50_000] {
            let (a, m, d) = fecha(z);
            assert_eq!(dias(a, m, d), z);
        }
        assert_eq!(iso("2026-12-23T18:32:25.722Z"), Some(20_810 * 86_400 + 18 * 3600 + 32 * 60 + 25));
        assert_eq!(iso("no"), None);
        let t = 1_798_050_000;
        assert_eq!(de_local(t + desfase(t)), t);
    }

    #[test]
    fn lee_el_uso_de_claude() {
        let t = de_local(dias(2026, 12, 23) * 86_400 + 14 * 3600);
        let v = leer_claude(
            "You are currently using your subscription\n\nCurrent session: 9% used · 1h 24m of 5h · resets Dec 23, 5:10pm (Europe/Madrid)\n\
             Current week (all models): 7% used · day 1 of 7 · resets Dec 29, 9pm (Europe/Madrid)\nCurrent week (Opus): 12.5% used · resets Jan 2, 12am (X)\n\nLast 24h · 477 requests",
            t,
        );
        assert_eq!(v.iter().map(|l| (l.nombre.as_str(), l.usado)).collect::<Vec<_>>(), [("5 horas", 9.0), ("Semana", 7.0), ("Semana · Opus", 12.5)]);
        assert_eq!(v[0].renueva, Some(t + 3 * 3600 + 600));
        assert_eq!(v[1].renueva, Some(de_local(dias(2026, 12, 29) * 86_400 + 21 * 3600)));
        assert_eq!(v[2].renueva, Some(de_local(dias(2027, 1, 2) * 86_400)));
        assert!(leer_claude("Not logged in · Please run /login", t).is_empty());
        // Sin día: la próxima vez que den esa hora.
        assert_eq!(renueva("5pm", t), Some(t + 3 * 3600));
        assert_eq!(renueva("1pm", t), Some(t + 23 * 3600));
    }

    #[test]
    fn lee_el_uso_de_chatgpt() {
        let r = serde_json::json!({"primary": {"usedPercent": 0, "windowDurationMins": 300, "resetsAt": 50}, "secondary": {"usedPercent": 65, "windowDurationMins": 10080, "resetsAt": 90}});
        let v = leer_chatgpt(&r, "usedPercent", "windowDurationMins", "resetsAt");
        assert_eq!(v.iter().map(|l| (l.nombre.as_str(), l.usado, l.renueva)).collect::<Vec<_>>(), [("5 horas", 0.0, Some(50)), ("Semana", 65.0, Some(90))]);
        assert!(leer_chatgpt(&serde_json::json!({"primary": null, "secondary": null}), "a", "b", "c").is_empty());
        assert_eq!((v[1].ahora(80), v[1].ahora(90)), (65.0, 0.0));
    }

    #[test]
    fn lee_el_uso_de_gemini() {
        let v: Value = serde_json::from_str(
            r#"{"groups":[{"name":"Gemini Models","buckets":[{"name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.75,"reset_time":"2026-12-31T12:52:56Z"},
            {"name":"Five Hour Limit","window":"5h","reset_time":"2026-12-24T12:00:00Z"}]},{"name":"Claude and GPT Models","buckets":[{"window":"weekly","remaining_fraction":1}, {"window":"weekly"}]}]}"#,
        )
        .unwrap();
        let l = leer_gemini(&v);
        assert_eq!(
            l.iter().map(|l| (l.nombre.as_str(), l.corto.as_str(), l.usado)).collect::<Vec<_>>(),
            [("Semana", "Sem", 25.0), ("5 horas", "5 h", 100.0), ("Semana · Claude and GPT", "Claude", 0.0)]
        );
        assert_eq!(l[0].renueva, iso("2026-12-31T12:52:56Z"));
        assert!(leer_gemini(&Value::Null).is_empty());
        assert_eq!((motivo("Please sign in first"), motivo("boom")), (Fallo::SinSesion, Fallo::NoResponde));
    }

    #[test]
    fn lee_el_uso_de_opencode() {
        let r = leer_opencode("│Sessions      42 │\n│Total Cost      $1,234.50 │\n│Input      8.9M │\n│Output     299.6K │\n│Cache Read  166.7M │\n│Cache Write   7 │\n").unwrap();
        assert_eq!((r.tokens, r.coste), (Some(9_199_607), Some(1234.5)));
        assert!(leer_opencode("error").is_none());
    }

    #[test]
    fn cuenta_cada_respuesta_una_vez() {
        let mut c = Cuenta { desde: iso("2026-12-23T05:00:00").unwrap(), ..Default::default() };
        let p = Path::new("a");
        let l = |id: &str, h: &str, s: u64| format!(r#"{{"timestamp":"2026-12-23T{h}:00.0Z","message":{{"id":"{id}","usage":{{"input_tokens":10,"cache_creation_input_tokens":5,"cache_read_input_tokens":9999,"output_tokens":{s}}}}}}}"#);
        for x in [l("a", "04:00", 1), l("b", "06:00", 5), l("b", "06:00", 25), l("b", "06:00", 25), l("c", "07:00", 0)] {
            c.linea(x.as_bytes(), p, Cual::Claude);
        }
        assert_eq!(c.suma, 40 + 15);
        let mut c = Cuenta { desde: c.desde, ..Default::default() };
        let l = |h: &str, e: u64, k: u64, s: u64| format!(r#"{{"timestamp":"2026-12-23T{h}:00.0Z","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{e},"cached_input_tokens":{k},"output_tokens":{s}}}}}}}}}"#);
        for x in [l("04:00", 100, 50, 10), l("06:00", 200, 120, 20), l("06:01", 200, 120, 20)] {
            c.linea(x.as_bytes(), p, Cual::ChatGpt);
        }
        assert_eq!(c.suma, 40);
        let mut c = Cuenta { desde: c.desde, ..Default::default() };
        for h in ["04:00", "06:00", "06:00"] {
            c.linea(format!(r#"{{"id":"g{h}","timestamp":"2026-12-23T{h}:00.0Z","type":"gemini","tokens":{{"input":100,"output":5,"cached":60,"thoughts":3,"total":108}}}}"#).as_bytes(), p, Cual::Gemini);
        }
        assert_eq!(c.suma, 48);
    }

    #[test]
    fn empieza_a_leer_cerca_de_hoy() {
        let p = std::env::temp_dir().join(format!("vorztokens-{}.jsonl", std::process::id()));
        let relleno = "x".repeat(1 << 20);
        let mut t = String::new();
        for d in 10..24 {
            t += &format!("{{\"timestamp\":\"2026-12-{d}T12:00:00.0Z\",\"r\":\"{relleno}\"}}\n");
        }
        std::fs::write(&p, &t).unwrap();
        let mut f = File::open(&p).unwrap();
        let a = arranque(&mut f, iso("2026-12-22T00:00:00").unwrap()).unwrap() as usize;
        let b = arranque(&mut f, 0).unwrap();
        let _ = std::fs::remove_file(&p);
        assert!(a > 0 && a < t.find("2026-12-22").unwrap(), "{a}");
        assert_eq!(b, 0);
    }

    /// Con lo de este equipo: qué responde cada programa y cuánto tarda la cuenta.
    #[test]
    #[ignore]
    fn en_este_equipo() {
        for c in TODOS {
            let t = Instant::now();
            println!("{c:?} {:?} en {:.1?}", preguntar(c), t.elapsed());
            let mut k = Cuenta::default();
            let t = Instant::now();
            let n = k.al_dia(c);
            println!("  tokens de hoy {n} en {:.2?}, {} registros", t.elapsed(), k.leido.len());
            let t = Instant::now();
            println!("  otra vez {} en {:.2?}", k.al_dia(c), t.elapsed());
        }
    }
}
