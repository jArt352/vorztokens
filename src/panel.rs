//! El panel: se arrastra desde cualquier sitio, se agranda desde los bordes y se pega a los de
//! la pantalla. Según el tamaño, cambia de formato.

use crate::ajustes::Ajustes;
use crate::dormido::{self, Sigue};
use crate::menu::{self, Nodo};
use crate::nueva::Nueva;
use crate::sistema::{self, Icono};
use crate::uso::{self, Cual, Fallo, Lector, Limite, Servicio, Uso};
use crate::{blanco, datos, estilo_de_sistema, hwnd, poner_estilo, seguir_fondo, tono, velo, CRISTAL, TENUE, TEXTO};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Context, CornerRadius, CursorIcon, FontFamily, FontId, Galley, Id, Painter, Pos2, Rect, Sense,
    Shape, Stroke, StrokeKind, Vec2,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const TITULO: &str = "VorzTokens · Uso"; // distinto del de una carpeta con ese nombre
const AIRE: f32 = 12.0; // margen transparente alrededor, para la sombra
const RADIO: u8 = 18;
const SEPARA: f32 = 8.0; // distancia al borde cuando se ancla
const IMAN: f32 = 16.0;
const MIN: Vec2 = vec2(240.0, 76.0);
const MAX: Vec2 = vec2(900.0, 700.0);
const NORMAL: Vec2 = vec2(320.0, 360.0);
/// En pequeño: el ancho según cuántas IA se enseñen, y el alto.
const COMPACTO: ([f32; 4], f32) = ([240.0, 400.0, 540.0, 700.0], 84.0);
/// Por debajo de este alto, formato compacto.
const BAJO: f32 = 150.0;
const FUERTE: &str = "fuerte";

// Medidas del formato normal.
const CABECERA: f32 = 50.0;
const PIE: f32 = 12.0;
const TITULO_IA: f32 = 28.0;
const SIN_LIMITES: f32 = 36.0;
const ENTRE: f32 = 14.0;
const HUECO: f32 = 32.0;
/// Lo que puede ocupar cada límite: de lo más junto a lo más amplio.
const PASO: (f32, f32) = (24.0, 58.0);

const NARANJA: Color32 = Color32::from_rgb(222, 128, 98);
const VERDE: Color32 = Color32::from_rgb(76, 190, 156);
const AZUL: Color32 = Color32::from_rgb(104, 152, 246);
const PLATA: Color32 = Color32::from_rgb(176, 184, 204);
pub const AMBAR: Color32 = Color32::from_rgb(246, 196, 92);
const ROJO: Color32 = Color32::from_rgb(244, 104, 104);

// ---------------------------------------------------------------- lo que se recuerda

/// Una IA y si se enseña. El orden de la lista es el del panel.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Puesto {
    pub cual: Cual,
    pub ver: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Preferencias {
    /// Está activado: se abre al iniciar sesión.
    activo: bool,
    /// Dónde está este programa, para que otros (la Barra) puedan abrirlo.
    exe: String,
    /// Estaba a la vista la última vez.
    visible: bool,
    /// Sitio y tamaño del panel, en píxeles (0 de ancho: aún sin colocar).
    x: i32,
    y: i32,
    ancho: i32,
    alto: i32,
    /// A qué borde está pegado: -1 izquierda/arriba, 1 derecha/abajo, 0 a ninguno.
    ancla: (i32, i32),
    /// Lo que ocupa cada límite, según el alto que se le dio a mano. Con eso, el panel crece o
    /// encoge solo al cambiar lo que se enseña.
    paso: Option<f32>,
    pub encima: bool,
    pub fijo: bool,
    pub servicios: Vec<Puesto>,
    pub ver_tokens: bool,
    pub ver_renueva: bool,
    pub ver_plan: bool,
    /// Se enseña lo que queda en vez de lo gastado.
    pub libre: bool,
    /// El programa se pone al día solo.
    pub actualizar: bool,
    /// De la 0.1, que solo tenía estos dos.
    #[serde(skip_serializing_if = "Option::is_none")]
    claude: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chatgpt: Option<bool>,
}

impl Default for Preferencias {
    fn default() -> Self {
        Self {
            activo: false,
            exe: String::new(),
            visible: true,
            x: 0,
            y: 0,
            ancho: 0,
            alto: 0,
            ancla: (1, -1),
            paso: None,
            encima: true,
            fijo: false,
            servicios: vec![],
            ver_tokens: true,
            ver_renueva: true,
            ver_plan: true,
            libre: false,
            actualizar: true,
            claude: None,
            chatgpt: None,
        }
    }
}

impl Preferencias {
    /// Pone en la lista las IA que falten: la primera vez, a la vista las que haya en el equipo.
    /// OpenCode no, porque no tiene límites que vigilar: se añade desde los ajustes.
    fn completar(&mut self, instalada: impl Fn(Cual) -> bool) {
        let nueva = self.servicios.is_empty();
        let antes = [(Cual::Claude, self.claude.take()), (Cual::ChatGpt, self.chatgpt.take())];
        for cual in uso::TODOS {
            if !self.servicios.iter().any(|p| p.cual == cual) {
                let dicho = antes.iter().find(|a| a.0 == cual).and_then(|a| a.1);
                self.servicios.push(Puesto { cual, ver: nueva && dicho.unwrap_or_else(|| cual != Cual::OpenCode && instalada(cual)) });
            }
        }
        if self.a_la_vista().is_empty() {
            for p in &mut self.servicios {
                p.ver = matches!(p.cual, Cual::Claude | Cual::ChatGpt);
            }
        }
    }

    pub fn a_la_vista(&self) -> Vec<Cual> {
        self.servicios.iter().filter(|p| p.ver).map(|p| p.cual).collect()
    }

    /// La enseña o la quita; siempre queda una.
    pub fn alternar(&mut self, c: Cual) {
        let sola = self.a_la_vista() == [c];
        if let Some(p) = self.servicios.iter_mut().find(|p| p.cual == c && !sola) {
            p.ver = !p.ver;
        }
    }
}

fn archivo() -> PathBuf {
    datos().join("ajustes.json")
}

fn cargar() -> Preferencias {
    std::fs::read_to_string(archivo()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn guardar(p: &Preferencias) {
    if let Ok(t) = serde_json::to_string_pretty(p) {
        let _ = std::fs::write(archivo(), t);
    }
}

fn ventana() -> Option<HWND> {
    unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(TITULO)).ok() }
}

pub fn activo() -> bool {
    cargar().activo
}

pub fn apuntar_exe(exe: &std::path::Path) {
    let mut p = cargar();
    p.exe = exe.display().to_string();
    guardar(&p);
}

pub fn abierto() -> bool {
    ventana().is_some()
}

/// Está a la vista (escondido tiene una región vacía).
fn visible() -> bool {
    use windows::Win32::Graphics::Gdi::{GetWindowRgnBox, NULLREGION};
    ventana().is_some_and(|h| unsafe { GetWindowRgnBox(h, &mut RECT::default()) != NULLREGION })
}

/// Lo enseña o lo esconde. Es la misma señal que usa la Barra.
pub fn senal() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::System::Threading::CreateEventW;
    unsafe { CreateEventW(None, false, false, &HSTRING::from("Local\\VorzTokensAlternar")).ok() }
}

/// Lo enseña si está abierto pero escondido.
pub fn sacar() {
    if visible() {
        return;
    }
    if let Some(e) = senal() {
        unsafe {
            let _ = windows::Win32::System::Threading::SetEvent(e);
            let _ = windows::Win32::Foundation::CloseHandle(e);
        }
    }
}

/// Cierra la ventana sin cambiar si está puesto o no.
pub fn cerrar() {
    if let Some(h) = ventana() {
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let t = Instant::now();
        while ventana().is_some() && t.elapsed().as_secs() < 2 {
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

fn poner(si: bool) {
    let mut p = cargar();
    if p.activo != si {
        p.activo = si;
        guardar(&p);
    }
}

pub fn activar() {
    poner(true);
}

pub fn desactivar() {
    poner(false);
    cerrar();
}

/// Lo que se elige en el menú de clic derecho.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Elegido {
    Actualizar,
    Servicio(Cual),
    Ajustes,
    Encima,
    Fijo,
    Compacto,
    Normal,
    /// Que se abra al iniciar sesión, o que no.
    Arranque,
    /// Esconderlo o enseñarlo.
    Alternar,
    /// Apagarlo del todo.
    Desactivar,
}

// ---------------------------------------------------------------- sitio y tamaño (píxeles)

#[derive(Clone, Copy, PartialEq, Debug)]
struct Caja {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

pub fn centro(ancho: f32, alto: f32, ppp: f32) -> Pos2 {
    let a = area();
    pos2((a.x0 + a.x1) / 2.0 / ppp - ancho / 2.0, ((a.y0 + a.y1) / 2.0 / ppp - alto / 2.0).max(a.y0 / ppp))
}

pub fn alto_libre(ppp: f32) -> f32 {
    let a = area();
    (a.y1 - a.y0) / ppp
}

fn area() -> Caja {
    let mut r = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut r as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    Caja { x0: r.left as f32, y0: r.top as f32, x1: r.right as f32, y1: r.bottom as f32 }
}

/// El área de la pantalla en la que está el punto (con varios monitores).
fn area_en(x: f32, y: f32) -> Caja {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let m = MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, MONITOR_DEFAULTTONEAREST);
        let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut i).as_bool() {
            let r = i.rcWork;
            return Caja { x0: r.left as f32, y0: r.top as f32, x1: r.right as f32, y1: r.bottom as f32 };
        }
    }
    area()
}

/// Mueve el panel; cerca de un borde (o del centro) se pega. Devuelve también a qué se pegó.
fn mover(c: Caja, a: Caja, separa: f32, iman: f32) -> (Caja, (i32, i32)) {
    let eje = |v0: f32, v1: f32, a0: f32, a1: f32| -> (f32, i32) {
        let l = v1 - v0;
        // Los bordes son un tope: por mucho que se empuje, no se sale.
        let v0 = v0.clamp(a0 + separa, (a1 - separa - l).max(a0 + separa));
        let opciones = [(a0 + separa, -1), (a1 - separa - l, 1), ((a0 + a1 - l) / 2.0, 0)];
        match opciones.into_iter().filter(|o| (o.0 - v0).abs() <= iman).min_by(|p, q| (p.0 - v0).abs().total_cmp(&(q.0 - v0).abs())) {
            Some(o) => o,
            None => (v0, 0),
        }
    };
    let (x, ax) = eje(c.x0, c.x1, a.x0, a.x1);
    let (y, ay) = eje(c.y0, c.y1, a.y0, a.y1);
    (Caja { x0: x, y0: y, x1: x + c.x1 - c.x0, y1: y + c.y1 - c.y0 }, (ax, ay))
}

/// Cambia el tamaño tirando de los lados indicados (-1, 0, 1 en cada eje).
fn estirar(c: Caja, lados: (i32, i32), d: (f32, f32), a: Caja, separa: f32, iman: f32, ppp: f32) -> Caja {
    let eje = |v0: f32, v1: f32, lado: i32, d: f32, a0: f32, a1: f32, min: f32, max: f32| -> (f32, f32) {
        let pega = |v: f32, g: f32| if (v - g).abs() <= iman { g } else { v };
        match lado {
            -1 => (pega(v0 + d, a0 + separa).max(a0 + separa).clamp(v1 - max, v1 - min), v1),
            1 => (v0, pega(v1 + d, a1 - separa).min(a1 - separa).clamp(v0 + min, v0 + max)),
            _ => (v0, v1),
        }
    };
    let (x0, x1) = eje(c.x0, c.x1, lados.0, d.0, a.x0, a.x1, MIN.x * ppp, MAX.x * ppp);
    let (y0, y1) = eje(c.y0, c.y1, lados.1, d.1, a.y0, a.y1, MIN.y * ppp, MAX.y * ppp);
    Caja { x0, y0, x1, y1 }
}

/// Lo recoloca cuando cambia el área libre (la barra pasa a otro borde, otra resolución…).
fn recolocar(c: Caja, ancla: (i32, i32), a: Caja, separa: f32) -> Caja {
    let eje = |v0: f32, v1: f32, an: i32, a0: f32, a1: f32| {
        let l = (v1 - v0).min(a1 - a0 - 2.0 * separa);
        let x = match an {
            -1 => a0 + separa,
            1 => a1 - separa - l,
            _ => v0.clamp(a0 + separa, (a1 - separa - l).max(a0 + separa)),
        };
        (x, x + l)
    };
    let (x0, x1) = eje(c.x0, c.x1, ancla.0, a.x0, a.x1);
    let (y0, y1) = eje(c.y0, c.y1, ancla.1, a.y0, a.y1);
    Caja { x0, y0, x1, y1 }
}

fn cursor() -> (f32, f32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x as f32, p.y as f32)
}

fn boton_pulsado() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    // Con los botones del ratón intercambiados, el principal es el otro.
    unsafe {
        let b = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(b.0 as i32) < 0
    }
}

/// Un juego o un vídeo ocupa toda la pantalla: el panel no debe taparlo.
pub fn pantalla_completa() -> bool {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    unsafe {
        let h = GetForegroundWindow();
        let mut clase = [0u16; 64];
        let n = GetClassNameW(h, &mut clase) as usize;
        let clase = String::from_utf16_lossy(&clase[..n]);
        if h.0.is_null() || ["Progman", "WorkerW", "Shell_TrayWnd"].contains(&clase.as_str()) {
            return false;
        }
        let mut r = RECT::default();
        let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        GetWindowRect(h, &mut r).is_ok()
            && GetMonitorInfoW(m, &mut i).as_bool()
            && GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CAPTION.0 != WS_CAPTION.0
            && r.left <= i.rcMonitor.left
            && r.top <= i.rcMonitor.top
            && r.right >= i.rcMonitor.right
            && r.bottom >= i.rcMonitor.bottom
    }
}

// ---------------------------------------------------------------- textos

/// «2 h 05 min», «6 d 7 h».
fn cuanto(s: i64) -> String {
    let m = (s.max(0) + 59) / 60;
    match m {
        0..=59 => format!("{m} min"),
        60..=1439 => format!("{} h {:02} min", m / 60, m % 60),
        _ => format!("{} d {} h", m / 1440, m % 1440 / 60),
    }
}

/// «17:10», «mañana 9:00», «mar 21:00».
fn a_las(t: i64) -> String {
    let (h, m, d) = uso::hora_local(t);
    let dia = match d {
        i64::MIN..=0 => "",
        1 => "mañana ",
        _ => ["lun ", "mar ", "mié ", "jue ", "vie ", "sáb ", "dom "][uso::dia_semana(t)],
    };
    format!("{dia}{h}:{m:02}")
}

/// «1,2 M», «86 mil».
fn miles(n: u64) -> String {
    let x = n as f64;
    match n {
        0..=999 => n.to_string(),
        1000..=999_499 => format!("{:.0} mil", x / 1e3),
        999_500..=9_949_999 => format!("{:.1} M", x / 1e6).replace('.', ","),
        _ => format!("{:.0} M", x / 1e6),
    }
}

fn mayuscula(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().collect::<String>() + c.as_str())
}

fn que_pasa(c: Cual, s: &Servicio) -> String {
    match (c, s.fallo) {
        (Cual::Claude, Fallo::NoInstalado) => "Hace falta Claude Code en este PC.",
        (Cual::ChatGpt, Fallo::NoInstalado) => "Hace falta la app de ChatGPT con Codex.",
        (Cual::Gemini, Fallo::NoInstalado) => "Hace falta Antigravity CLI, de Google.",
        (Cual::OpenCode, Fallo::NoInstalado) => "Hace falta OpenCode en este PC.",
        (Cual::Claude, Fallo::SinSesion) => "Inicia sesión en Claude Code: abre una consola y escribe claude.",
        (Cual::ChatGpt, Fallo::SinSesion) => "Inicia sesión en la app de ChatGPT.",
        (Cual::Gemini, Fallo::SinSesion) => "Inicia sesión en Antigravity: abre una consola y escribe agy.",
        (_, Fallo::SinSesion | Fallo::NoResponde) => "No responde. Se volverá a intentar.",
        (Cual::OpenCode, Fallo::Ninguno) if s.tokens.is_some() => {
            return match s.coste {
                Some(d) if d >= 0.005 => format!("{} gastados hoy", dolares(d)),
                _ => "Sin gasto hoy. No tiene límite propio.".into(),
            }
        }
        _ => "Consultando…",
    }
    .into()
}

/// «0,42 $»
fn dolares(d: f64) -> String {
    format!("{d:.2} $").replace('.', ",")
}

pub fn nombre(c: Cual) -> &'static str {
    match c {
        Cual::Claude => "Claude",
        Cual::ChatGpt => "ChatGPT",
        Cual::Gemini => "Gemini",
        Cual::OpenCode => "OpenCode",
    }
}

pub fn color(c: Cual) -> Color32 {
    match c {
        Cual::Claude => NARANJA,
        Cual::ChatGpt => VERDE,
        Cual::Gemini => AZUL,
        Cual::OpenCode => PLATA,
    }
}

/// (la barra, el número) según lo gastado.
fn tonos(c: Cual, usado: f32) -> (Color32, Color32) {
    if usado >= 90.0 {
        (ROJO, ROJO)
    } else if usado >= 75.0 {
        (color(c), AMBAR)
    } else {
        (color(c), TEXTO)
    }
}

// ---------------------------------------------------------------- reparto

/// Cuántas IA caben al lado en ese ancho.
fn columnas(ancho: f32, n: usize) -> usize {
    (((ancho + HUECO) / (200.0 + HUECO)) as usize).clamp(1, n.max(1))
}

/// (alto que no cambia, filas de límites) de unas IA con esos límites cada una, en columnas.
fn reparto(limites: &[usize], columnas: usize) -> (f32, f32) {
    let filas = limites.chunks(columnas).map(|g| g.iter().copied().max().unwrap_or(0));
    let n = filas.clone().count() as f32;
    let vacias = filas.clone().filter(|f| *f == 0).count() as f32;
    (n * TITULO_IA + (n - 1.0) * ENTRE + vacias * SIN_LIMITES, filas.sum::<usize>() as f32)
}

/// Lo que ocupa cada límite cuando sobra sitio: con la línea de cuándo se renueva, o sin ella.
fn paso_comodo(renueva: bool) -> f32 {
    if renueva { PASO.1 } else { 38.0 }
}

// ---------------------------------------------------------------- dibujo

pub fn fuerte(t: f32) -> FontId {
    FontId::new(t, FontFamily::Name(FUERTE.into()))
}

/// Letra del sistema, normal y seminegrita.
fn poner_letras(ctx: &Context) {
    let mut f = egui::FontDefinitions::default();
    let reserva = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut cargar = |nombre: &str, archivo: &str| {
        let Some(b) = eframe::fuente(std::path::Path::new(&format!(r"C:\Windows\Fonts\{archivo}"))) else { return false };
        f.font_data.insert(nombre.into(), Arc::new(b));
        true
    };
    let (mut normal, mut negrita) = (vec![], vec![]);
    if cargar("segoe", "segoeui.ttf") {
        normal.push("segoe".to_string());
    }
    if cargar("segoe-sb", "seguisb.ttf") || cargar("segoe-sb", "segoeuib.ttf") {
        negrita.push("segoe-sb".to_string());
    }
    negrita.extend(normal.clone());
    normal.extend(reserva.clone());
    negrita.extend(reserva);
    f.families.insert(FontFamily::Proportional, normal);
    f.families.insert(FontFamily::Name(FUERTE.into()), negrita);
    ctx.set_fonts(f);
}

/// Texto en una línea, con «…» si no cabe.
pub fn recortado(p: &Painter, t: &str, f: FontId, c: Color32, ancho: f32) -> Arc<Galley> {
    let mut j = egui::text::LayoutJob::simple_singleline(t.to_string(), f, c);
    j.wrap = egui::text::TextWrapping::truncate_at_width(ancho.max(10.0));
    p.layout_job(j)
}

#[derive(Clone, Copy, PartialEq)]
enum Dibujo {
    Girar(f32),
    Mas,
    Cerrar,
}

fn dibujar(p: &Painter, d: Dibujo, c: Pos2, r: f32, col: Color32) {
    let tz = Stroke::new((r * 0.17).max(1.4), col);
    match d {
        Dibujo::Girar(g) => {
            let en = |a: f32, l: f32| c + vec2(a.cos(), a.sin()) * l;
            let l = r * 0.72;
            p.add(Shape::line((0..=20).map(|k| en(g + k as f32 / 20.0 * 5.0, l)).collect(), tz));
            let f = g + 5.0;
            let q = en(f, l);
            let (t, n) = (vec2(-f.sin(), f.cos()), vec2(f.cos(), f.sin()));
            p.add(Shape::convex_polygon(vec![q + t * r * 0.5, q + n * r * 0.4, q - n * r * 0.4], col, Stroke::NONE));
        }
        Dibujo::Mas => {
            for k in -1..=1 {
                p.circle_filled(c + vec2(k as f32 * r * 0.6, 0.0), r * 0.15, col);
            }
        }
        Dibujo::Cerrar => {
            let q = r * 0.5;
            p.line_segment([c + vec2(-q, -q), c + vec2(q, q)], tz);
            p.line_segment([c + vec2(q, -q), c + vec2(-q, q)], tz);
        }
    }
}

fn barra(p: &Painter, r: Rect, usado: f32, c: Color32) {
    let rad = CornerRadius::same((r.height() / 2.0) as u8);
    p.rect_filled(r, rad, velo(38));
    if usado > 0.0 {
        let w = (r.width() * (usado / 100.0).min(1.0)).max(r.height());
        p.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())), rad, c);
    }
}

// ---------------------------------------------------------------- la ventana

struct Gesto {
    raton: (f32, f32),
    caja: Caja,
    /// (0, 0): mover; si no, los lados de los que se tira.
    lados: (i32, i32),
}

struct Panel {
    pref: Preferencias,
    lector: Lector,
    demo: bool,
    h: Option<isize>,
    caja: Option<Caja>,
    puesta: Option<Caja>,
    area: Option<Caja>,
    gesto: Option<Gesto>,
    /// Alto fijo y filas de límites de lo que se enseña ahora.
    forma: (f32, f32),
    menu: Option<menu::Abierto>,
    ajustes: Option<Ajustes>,
    nueva: Nueva,
    revisado: Instant,
    entorno: Entorno,
    /// Desde cuándo no se ve.
    escondido: Instant,
    /// La barra o el icono han pedido enseñarlo o esconderlo.
    pedido: Arc<AtomicBool>,
    menu_pedido: Arc<AtomicBool>,
    completa: bool,
    /// Lo que sabe el lector que está a la vista: por lo demás no pregunta.
    avisado: Vec<Cual>,
    /// 0: escondido; 1: a la vista.
    alfa: f32,
    oculta: bool,
    _icono: Option<Icono>,
    salir: bool,
}

/// Se ha cerrado la ventana para seguir esperando sin ella.
static A_DORMIR: AtomicBool = AtomicBool::new(false);
/// Escondido este rato, ya no merece la pena tener la ventana.
const SUENO: Duration = Duration::from_secs(30);

/// Al iniciar sesión: si estaba escondido, ni se llega a crear la ventana.
pub fn iniciar() -> eframe::Result {
    if cargar().visible {
        return abrir_ventana(false, false);
    }
    dormir();
    Ok(())
}

pub fn dormir() {
    let p = cargar();
    dormido::dormir(p.actualizar, move |alternar| {
        let mut p = cargar();
        if alternar {
            p.visible = !p.visible;
            guardar(&p);
        }
        match p.visible {
            true if !pantalla_completa() => Sigue::Despierta("--despertar".into()),
            // Volverá en cuanto acabe el juego o el vídeo.
            true => Sigue::Durmiendo(Some(Duration::from_secs(1))),
            false => Sigue::Durmiendo(None),
        }
    });
}

pub fn con_menu() -> String {
    "--menu".into()
}

pub fn abrir_con_menu() -> eframe::Result {
    abrir_como(false, false, true)
}

/// `ver`: se enseña aunque la última vez se dejara escondido.
pub fn abrir_ventana(demo: bool, ver: bool) -> eframe::Result {
    abrir_como(demo, ver, false)
}

fn abrir_como(demo: bool, ver: bool, menu: bool) -> eframe::Result {
    if !dormido::turno(!demo) {
        if ver && !demo {
            sacar();
        }
        return Ok(());
    }
    let mut pref = cargar();
    // Copiado a mano a otro sitio, se apunta el nuevo; si no, manda el instalado.
    if !demo && !std::path::Path::new(&pref.exe).exists() {
        pref.exe = std::env::current_exe().unwrap_or_default().display().to_string();
        guardar(&pref);
    }
    if demo {
        pref = Preferencias { activo: pref.activo, ..Default::default() };
    }
    pref.completar(|c| demo || c.instalado());
    pref.visible |= ver;
    let opciones = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITULO)
            .with_inner_size(NORMAL + Vec2::splat(2.0 * AIRE))
            .with_position([-4000.0, -4000.0]) // se coloca antes de enseñarla
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false)
            .with_resizable(false),
        ..Default::default()
    };
    let r = eframe::run_native(
        TITULO,
        opciones,
        Box::new(move |cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            seguir_fondo(&cc.egui_ctx);
            poner_estilo(&cc.egui_ctx);
            poner_letras(&cc.egui_ctx);
            cc.egui_ctx.style_mut(|s| s.interaction.selectable_labels = false);
            let pedido = Arc::new(AtomicBool::new(false));
            if let Some(e) = senal() {
                let (e, p, c) = (e.0 as isize, pedido.clone(), cc.egui_ctx.clone());
                std::thread::spawn(move || {
                    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
                    use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
                    while unsafe { WaitForSingleObject(HANDLE(e as *mut _), INFINITE) } == WAIT_OBJECT_0 {
                        p.store(true, Ordering::Relaxed);
                        c.request_repaint();
                    }
                });
            }
            let menu_pedido = Arc::new(AtomicBool::new(menu));
            let icono = (!demo).then(|| {
                let (p, m, c) = (pedido.clone(), menu_pedido.clone(), cc.egui_ctx.clone());
                Icono::poner(move |derecho| {
                    if derecho { &m } else { &p }.store(true, Ordering::Relaxed);
                    c.request_repaint();
                })
            });
            let (c, c2, c3) = (cc.egui_ctx.clone(), cc.egui_ctx.clone(), cc.egui_ctx.clone());
            if let Some(i) = &icono {
                i.novedades();
            }
            Ok(Box::new(Panel {
                nueva: Nueva::vigilar(pref.actualizar, demo, move || c2.request_repaint()),
                lector: Lector::nuevo(move || c.request_repaint(), demo),
                pref,
                demo,
                h: None,
                caja: None,
                puesta: None,
                area: None,
                gesto: None,
                forma: (0.0, 0.0),
                menu: None,
                ajustes: None,
                revisado: Instant::now(),
                entorno: Entorno::vigilar(move || c3.request_repaint()),
                escondido: Instant::now(),
                pedido,
                menu_pedido,
                completa: false,
                avisado: vec![],
                alfa: 0.0,
                oculta: false,
                _icono: icono,
                salir: false,
            }))
        }),
    );
    if A_DORMIR.load(Ordering::Relaxed) {
        dormido::relevo("--dormido");
    }
    r
}

/// Mira aparte si se mueve la Barra o algo ocupa toda la pantalla, y solo entonces despierta al panel:
/// redibujarlo por si acaso era casi todo lo que gastaba.
struct Entorno(Arc<Mutex<(f32, f32)>>);

impl Entorno {
    fn vigilar(avisar: impl Fn() + Send + 'static) -> Self {
        let centro = Arc::new(Mutex::new((0.0, 0.0)));
        let c = Arc::downgrade(&centro);
        std::thread::spawn(move || {
            let mut antes = None;
            while let Some((x, y)) = c.upgrade().map(|c| *c.lock().unwrap()) {
                let a = Some((pantalla_completa(), area_en(x, y)));
                if a != antes {
                    antes = a;
                    avisar();
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        Entorno(centro)
    }
}

impl Panel {
    fn guardar(&mut self) {
        if let Some(c) = self.caja {
            (self.pref.x, self.pref.y) = (c.x0 as i32, c.y0 as i32);
            (self.pref.ancho, self.pref.alto) = ((c.x1 - c.x0) as i32, (c.y1 - c.y0) as i32);
        }
        if !self.demo {
            // Esto puede haber cambiado desde fuera.
            let p = cargar();
            (self.pref.activo, self.pref.exe) = (p.activo, p.exe);
            guardar(&self.pref);
        }
    }

    /// Sitio, tamaño, orden en pantalla y arrastres. Todo en píxeles y directo a Windows.
    fn colocar(&mut self, ctx: &Context, ppp: f32) {
        if self.h.is_none() {
            self.h = ventana().map(|h| h.0 as isize);
        }
        let Some(h) = self.h.map(hwnd) else { return };
        estilo_de_sistema(h);
        if self.caja.is_none() {
            let nueva = self.pref.ancho <= 0;
            let a = if nueva { area() } else { area_en((self.pref.x + self.pref.ancho / 2) as f32, (self.pref.y + self.pref.alto / 2) as f32) };
            let (w, al) = if nueva { (NORMAL.x * ppp, NORMAL.y * ppp) } else { (self.pref.ancho as f32, self.pref.alto as f32) };
            let c = Caja { x0: self.pref.x as f32, y0: self.pref.y as f32, x1: self.pref.x as f32 + w, y1: self.pref.y as f32 + al };
            self.caja = Some(recolocar(c, self.pref.ancla, a, SEPARA * ppp));
            self.area = Some(a);
            // De la 0.1, que enseñaba dos IA con dos límites cada una: el mismo aire que tenía.
            let de_antes = (al / ppp - CABECERA - PIE - 2.0 * TITULO_IA - ENTRE) / 4.0;
            self.pref.paso.get_or_insert(if nueva || al / ppp < BAJO { PASO.1 } else { de_antes.clamp(PASO.0, PASO.1) });
        }
        if let Some(g) = &self.gesto {
            let m = cursor();
            let d = (m.0 - g.raton.0, m.1 - g.raton.1);
            if boton_pulsado() {
                let a = area_en(m.0, m.1);
                if g.lados == (0, 0) {
                    let c = Caja { x0: g.caja.x0 + d.0, y0: g.caja.y0 + d.1, x1: g.caja.x1 + d.0, y1: g.caja.y1 + d.1 };
                    let (c, ancla) = mover(c, a, SEPARA * ppp, IMAN * ppp);
                    self.caja = Some(c);
                    self.pref.ancla = ancla;
                } else {
                    self.caja = Some(estirar(g.caja, g.lados, d, a, SEPARA * ppp, IMAN * ppp * 0.6, ppp));
                }
                self.area = Some(a);
                ctx.request_repaint();
            } else {
                let alto = self.caja.map_or(0.0, |c| (c.y1 - c.y0) / ppp);
                if g.lados.1 != 0 && alto >= BAJO && self.forma.1 > 0.0 {
                    self.pref.paso = Some(((alto - CABECERA - PIE - self.forma.0) / self.forma.1).clamp(PASO.0, PASO.1));
                }
                self.gesto = None;
                self.guardar();
            }
        } else if self.revisado.elapsed().as_millis() > 100 {
            self.revisado = Instant::now();
            self.completa = pantalla_completa();
            if let Some(c) = self.caja {
                let centro = ((c.x0 + c.x1) / 2.0, (c.y0 + c.y1) / 2.0);
                *self.entorno.0.lock().unwrap() = centro;
                let a = area_en(centro.0, centro.1);
                if self.area != Some(a) {
                    self.area = Some(a);
                    self.caja = Some(recolocar(c, self.pref.ancla, a, SEPARA * ppp));
                }
            }
        }
        if self.caja != self.puesta {
            if let Some(c) = self.caja {
                let m = AIRE * ppp;
                unsafe {
                    let _ = SetWindowPos(
                        h,
                        Some(if self.pref.encima { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                        (c.x0 - m).round() as i32,
                        (c.y0 - m).round() as i32,
                        (c.x1 - c.x0 + 2.0 * m).round() as i32,
                        (c.y1 - c.y0 + 2.0 * m).round() as i32,
                        SWP_NOACTIVATE,
                    );
                }
                self.puesta = self.caja;
                ctx.request_repaint();
            }
        }
    }

    /// Se enseña o se esconde, con un fundido corto.
    fn aparecer(&mut self, ctx: &Context) {
        let Some(h) = self.h.map(hwnd) else { return };
        if self.pedido.swap(false, Ordering::Relaxed) {
            self.pref.visible = !self.pref.visible;
            self.guardar();
        }
        let ver = self.pref.visible && !self.completa;
        let vistos = if ver { self.pref.a_la_vista() } else { vec![] };
        if vistos != self.avisado {
            self.lector.visibles(&vistos);
            self.avisado = vistos;
        }
        let meta = if ver { 1.0 } else { 0.0 };
        if self.alfa != meta {
            let paso = ctx.input(|i| i.stable_dt).min(0.05) / 0.16;
            self.alfa = if meta > self.alfa { (self.alfa + paso).min(1.0) } else { (self.alfa - paso).max(0.0) };
            ctx.request_repaint();
        }
        let ocultar = self.alfa == 0.0;
        if ocultar != self.oculta {
            self.oculta = ocultar;
            use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
            unsafe {
                let r = ocultar.then(|| CreateRectRgn(0, 0, 0, 0));
                let _ = SetWindowRgn(h, r, true);
            }
            self.puesta = None; // al volver, otra vez encima
        }
    }

    fn elegir(&mut self, e: Elegido, ctx: &Context) {
        let ppp = ctx.pixels_per_point();
        match e {
            Elegido::Actualizar => return self.lector.actualizar(),
            Elegido::Ajustes => return Ajustes::abrir(&mut self.ajustes, ctx),
            Elegido::Servicio(c) => {
                self.pref.alternar(c);
                self.al_numero(ppp);
            }
            Elegido::Encima => {
                self.pref.encima = !self.pref.encima;
                self.puesta = None;
            }
            Elegido::Fijo => self.pref.fijo = !self.pref.fijo,
            Elegido::Compacto => self.medir(vec2(COMPACTO.0[self.pref.a_la_vista().len().clamp(1, 4) - 1], COMPACTO.1), ppp),
            Elegido::Normal => {
                self.pref.paso = Some(PASO.1);
                self.medir(NORMAL, ppp);
            }
            Elegido::Arranque => {
                let _ = sistema::arrancar_con_windows(!sistema::arranca_con_windows());
                return;
            }
            Elegido::Alternar => return self.pedido.store(true, Ordering::Relaxed),
            Elegido::Desactivar => {
                self.guardar();
                if !self.demo {
                    self.pref.activo = false;
                    guardar(&self.pref);
                }
                self.salir = true;
                return;
            }
        }
        self.guardar();
    }

    /// Cambia el tamaño creciendo desde el borde al que está pegado.
    fn medir(&mut self, t: Vec2, ppp: f32) {
        if let (Some(c), Some(a)) = (self.caja, self.area) {
            let (w, al) = (t.x * ppp, t.y * ppp);
            let x0 = if self.pref.ancla.0 == 1 { c.x1 - w } else { c.x0 };
            let y0 = if self.pref.ancla.1 == 1 { c.y1 - al } else { c.y0 };
            self.caja = Some(recolocar(Caja { x0, y0, x1: x0 + w, y1: y0 + al }, self.pref.ancla, a, SEPARA * ppp));
        }
    }

    /// En pequeño, el ancho sigue al número de IA.
    fn al_numero(&mut self, ppp: f32) {
        if let Some(c) = self.caja.filter(|c| (c.y1 - c.y0) / ppp < BAJO && !self.pref.fijo) {
            self.medir(vec2(COMPACTO.0[self.pref.a_la_vista().len().clamp(1, 4) - 1], (c.y1 - c.y0) / ppp), ppp);
        }
    }

    /// En normal, el alto sigue a lo que se enseña: ni cortado ni con huecos.
    fn al_contenido(&mut self, u: &Uso, ppp: f32) {
        let (Some(c), Some(paso)) = (self.caja, self.pref.paso) else { return };
        let (w, al) = ((c.x1 - c.x0) / ppp, (c.y1 - c.y0) / ppp);
        let v: Vec<usize> = self.pref.a_la_vista().iter().map(|c| u.de(*c).limites.len()).collect();
        let (fijo, filas) = reparto(&v, columnas(w - 36.0, v.len()));
        self.forma = (fijo, filas);
        if al < BAJO || self.gesto.is_some() {
            return;
        }
        let hueco = self.area.map_or(MAX.y, |a| (a.y1 - a.y0) / ppp - 2.0 * SEPARA);
        let nuevo = (CABECERA + PIE + fijo + filas * paso.min(paso_comodo(self.pref.ver_renueva))).clamp(BAJO + 2.0, MAX.y.min(hueco));
        if (nuevo - al).abs() > 1.5 {
            self.medir(vec2(w, nuevo), ppp);
            self.guardar();
        }
    }

    /// Nadie lo está tocando, así que se puede cerrar un momento para actualizarse.
    fn sin_usar(&self) -> bool {
        let m = cursor();
        let encima = self.pref.visible && self.caja.is_some_and(|c| m.0 >= c.x0 && m.0 <= c.x1 && m.1 >= c.y0 && m.1 <= c.y1);
        !encima && !self.completa && self.gesto.is_none() && self.menu.is_none() && self.ajustes.is_none()
    }

    fn abrir_menu(&mut self, ctx: &Context) {
        let o = |t: &str, e: Elegido| menu::orden(t, e);
        let m = |t: &str, si: bool, e: Elegido| if si { Nodo::Marcada(t.into(), e) } else { menu::orden(t, e) };
        let p = &self.pref;
        let nodos = vec![
            o("Actualizar ahora", Elegido::Actualizar),
            Nodo::Raya,
            Nodo::Grupo("IA que se muestran".into(), p.servicios.iter().map(|q| m(nombre(q.cual), q.ver, Elegido::Servicio(q.cual))).collect()),
            Nodo::Grupo("Tamaño".into(), vec![o("Compacto", Elegido::Compacto), o("Normal", Elegido::Normal)]),
            o("Ajustes…", Elegido::Ajustes),
            Nodo::Raya,
            m("Siempre encima", p.encima, Elegido::Encima),
            m("Bloquear posición y tamaño", p.fijo, Elegido::Fijo),
            m("Abrir al iniciar Windows", sistema::arranca_con_windows(), Elegido::Arranque),
            Nodo::Raya,
            o(if p.visible { "Ocultar" } else { "Mostrar" }, Elegido::Alternar),
            o("Cerrar el programa", Elegido::Desactivar),
        ];
        self.menu = Some(menu::abrir(nodos, ctx.clone()));
    }

    fn fondo(&self, p: &Painter, r: Rect) {
        let rad = CornerRadius::same(RADIO);
        p.add(egui::Shadow { offset: [0, 3], blur: 14, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(r, rad));
        p.rect_filled(r, rad, tono::oscuro(CRISTAL));
        p.rect_stroke(r, rad, Stroke::new(1.0f32, velo(44)), StrokeKind::Inside);
    }

    fn boton(&self, ui: &mut egui::Ui, id: &str, d: Dibujo, c: Pos2, tam: f32, ayuda: &str) -> bool {
        let r = Rect::from_center_size(c, vec2(tam, tam));
        let resp = ui.interact(r, Id::new(("boton", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let t = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.12);
        ui.painter().circle_filled(c, tam / 2.0, velo((34.0 * t) as u8));
        dibujar(ui.painter(), d, c, tam * 0.29, blanco((150.0 + 105.0 * t) as u8));
        let pulsado = resp.clicked();
        if self.gesto.is_none() {
            resp.on_hover_text(egui::RichText::new(ayuda).size(12.0));
        }
        pulsado
    }

    /// El número que se enseña: lo gastado o lo que queda.
    fn cifra(&self, usado: f32) -> f32 {
        if self.pref.libre { 100.0 - usado } else { usado }
    }

    fn compacto(&mut self, ui: &mut egui::Ui, r: Rect, u: &Uso, t: i64) {
        let v = self.pref.a_la_vista();
        let ancho = (r.width() - 32.0 - 22.0 * (v.len() - 1) as f32) / v.len() as f32;
        if ancho >= 120.0 || v.len() == 1 {
            self.compacto_en_fila(ui, r, u, t, &v, ancho);
        } else {
            self.compacto_apretado(ui, r, u, t, &v);
        }
        if ui.rect_contains_pointer(r) && self.gesto.is_none() && self.boton(ui, "cerrar", Dibujo::Cerrar, pos2(r.right() - 11.0, r.top() + 11.0), 18.0, "Ocultar") {
            self.elegir(Elegido::Alternar, ui.ctx());
        }
    }

    /// Sin sitio para todas al lado: una línea por IA con su límite más gastado.
    fn compacto_apretado(&self, ui: &egui::Ui, r: Rect, u: &Uso, t: i64, v: &[Cual]) {
        let p = ui.painter();
        let cols = (((r.width() - 32.0 + 18.0) / 116.0) as usize).clamp(1, v.len());
        let filas = v.len().div_ceil(cols);
        let ancho = (r.width() - 32.0 - 18.0 * (cols - 1) as f32) / cols as f32;
        let paso = ((r.height() - 14.0) / filas as f32).min(26.0);
        let arriba = r.center().y - paso * filas as f32 / 2.0;
        for (i, c) in v.iter().copied().enumerate() {
            let s = u.de(c);
            let (x, y) = (r.left() + 16.0 + (i % cols) as f32 * (ancho + 18.0), arriba + ((i / cols) as f32 + 0.5) * paso);
            let peor = s.limites.iter().map(|l| l.ahora(t)).reduce(f32::max);
            let (texto, tono) = match peor {
                Some(n) => (format!("{:.0} %", self.cifra(n)), tonos(c, n).1),
                None => (s.tokens.filter(|_| c == Cual::OpenCode).map_or("—".into(), miles), TEXTO),
            };
            p.circle_filled(pos2(x + 4.0, y), 4.0, color(c));
            let n = p.text(pos2(x + ancho, y), Align2::RIGHT_CENTER, texto, fuerte(12.5), tono);
            let g = recortado(p, nombre(c), FontId::proportional(12.5), blanco(215), n.left() - x - 19.0);
            p.galley(pos2(x + 13.0, y - g.size().y / 2.0), g, TEXTO);
        }
    }

    fn compacto_en_fila(&self, ui: &egui::Ui, r: Rect, u: &Uso, t: i64, v: &[Cual], ancho: f32) {
        let p = ui.painter();
        for (i, c) in v.iter().copied().enumerate() {
            let s = u.de(c);
            let x = r.left() + 16.0 + i as f32 * (ancho + 22.0);
            if i > 0 {
                p.line_segment([pos2(x - 11.0, r.top() + 14.0), pos2(x - 11.0, r.bottom() - 14.0)], Stroke::new(1.0f32, velo(28)));
            }
            let filas: Vec<&Limite> = s.limites.iter().take(if r.height() > 104.0 { 3 } else { 2 }).collect();
            let alto = 22.0 + 18.0 * filas.len().max(1) as f32;
            let mut y = r.center().y - alto / 2.0;
            p.circle_filled(pos2(x + 4.0, y + 9.0), 4.0, color(c));
            let hasta = p.text(pos2(x + 14.0, y + 9.0), Align2::LEFT_CENTER, nombre(c), fuerte(14.0), TEXTO).right();
            // El próximo en renovarse, si queda sitio.
            let falta = filas.first().filter(|l| l.ahora(t) > 0.0 && self.pref.ver_renueva).and_then(|l| l.renueva);
            let lado = match (falta, c, s.tokens) {
                (Some(q), ..) => vec![cuanto(q - t)],
                (_, Cual::OpenCode, Some(n)) if self.pref.ver_tokens => vec![format!("{} tokens", miles(n)), miles(n)],
                _ => vec![],
            };
            // El primero que quepa sin tocar el nombre.
            let lado = lado.into_iter().map(|q| p.layout_no_wrap(q, FontId::proportional(11.5), TENUE)).find(|g| x + ancho - g.size().x > hasta + 8.0);
            if let Some(g) = lado {
                p.galley(pos2(x + ancho - g.size().x, y + 9.0 - g.size().y / 2.0), g, TENUE);
            }
            y += 22.0;
            if filas.is_empty() {
                let que = que_pasa(c, s);
                let g = recortado(p, que.split(". ").next().unwrap_or(&que), FontId::proportional(11.5), TENUE, ancho);
                p.galley(pos2(x, y), g, TENUE);
            }
            for l in filas {
                let n = l.ahora(t);
                let (cb, cn) = tonos(c, n);
                let etiqueta = recortado(p, &l.corto, FontId::proportional(11.5), blanco(190), 34.0);
                p.galley(pos2(x, y + 9.0 - etiqueta.size().y / 2.0), etiqueta, TEXTO);
                p.text(pos2(x + ancho, y + 9.0), Align2::RIGHT_CENTER, format!("{:.0} %", self.cifra(n)), fuerte(12.0), cn);
                barra(p, Rect::from_min_max(pos2(x + 34.0, y + 6.5), pos2(x + ancho - 40.0, y + 11.5)), self.cifra(n), cb);
                y += 18.0;
            }
        }
    }

    fn normal(&mut self, ui: &mut egui::Ui, r: Rect, u: &Uso, t: i64) {
        let m = 18.0;
        let v = self.pref.a_la_vista();
        // ---- cabecera
        let y = r.top() + 25.0;
        let preguntando = v.iter().any(|c| u.de(*c).preguntando);
        let x = r.right() - m - 8.0;
        if self.boton(ui, "cerrar", Dibujo::Cerrar, pos2(x, y), 27.0, "Ocultar (vuelve desde la barra, el icono junto al reloj o Inicio)") {
            self.elegir(Elegido::Alternar, ui.ctx());
        }
        if self.boton(ui, "mas", Dibujo::Mas, pos2(x - 29.0, y), 27.0, "Elegir IA, ajustes y más") {
            self.abrir_menu(ui.ctx());
        }
        let giro = if preguntando { (ui.input(|i| i.time) * 4.0 % std::f64::consts::TAU) as f32 } else { -0.6 };
        if self.boton(ui, "girar", Dibujo::Girar(giro), pos2(x - 58.0, y), 27.0, "Actualizar ahora") && !preguntando {
            self.elegir(Elegido::Actualizar, ui.ctx());
        }
        ui.painter().text(pos2(r.left() + m, y), Align2::LEFT_CENTER, "Uso", fuerte(16.0), TEXTO);

        // ---- una bajo otra, o al lado las que quepan
        let zona = Rect::from_min_max(pos2(r.left() + m, r.top() + CABECERA), pos2(r.right() - m, r.bottom() - PIE));
        let cols = columnas(zona.width(), v.len());
        let ancho = (zona.width() - HUECO * (cols - 1) as f32) / cols as f32;
        let limites: Vec<usize> = v.iter().map(|c| u.de(*c).limites.len()).collect();
        let (fijo, filas) = reparto(&limites, cols);
        let paso = ((zona.height() - fijo) / filas.max(1.0)).clamp(PASO.0, paso_comodo(self.pref.ver_renueva));
        let amplio = paso >= 48.0;
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let mut y = zona.top();
        for (g, grupo) in v.chunks(cols).enumerate() {
            if g > 0 {
                p.line_segment([pos2(zona.left(), y - ENTRE / 2.0), pos2(zona.right(), y - ENTRE / 2.0)], Stroke::new(1.0f32, velo(24)));
            }
            for (i, c) in grupo.iter().copied().enumerate() {
                self.una(ui, &p, pos2(zona.left() + i as f32 * (ancho + HUECO), y), ancho, c, u.de(c), t, paso, amplio);
            }
            let mas = grupo.iter().map(|c| u.de(*c).limites.len()).max().unwrap_or(0);
            y += TITULO_IA + ENTRE + if mas == 0 { SIN_LIMITES } else { mas as f32 * paso };
        }
        // ---- de cuándo es, si no es de ahora
        let viejo = v.iter().map(|c| (c, u.de(*c))).filter(|(_, s)| !s.limites.is_empty() && !s.preguntando).map(|(c, s)| (t - s.visto, c.cada()));
        if let Some((hace, _)) = viejo.filter(|(hace, cada)| *hace > 2 * cada + 60).max() {
            ui.painter().text(pos2(r.left() + m + 38.0, r.top() + 26.0), Align2::LEFT_CENTER, format!("hace {}", cuanto(hace - 59)), FontId::proportional(12.0), AMBAR);
        }
        if preguntando {
            ui.ctx().request_repaint_after(Duration::from_millis(66));
        }
    }

    /// Una IA: nombre, plan, tokens de hoy y sus límites.
    #[allow(clippy::too_many_arguments)]
    fn una(&self, ui: &egui::Ui, p: &Painter, q: Pos2, ancho: f32, c: Cual, s: &Servicio, t: i64, paso: f32, amplio: bool) {
        let (x, y) = (q.x, q.y);
        let yt = y + 11.0;
        p.circle_filled(pos2(x + 5.0, yt), 5.0, color(c));
        let mut xn = p.text(pos2(x + 18.0, yt), Align2::LEFT_CENTER, nombre(c), fuerte(15.0), TEXTO).right();
        if !s.plan.is_empty() && self.pref.ver_plan {
            xn = p.text(pos2(xn + 7.0, yt), Align2::LEFT_CENTER, mayuscula(&s.plan), FontId::proportional(12.0), TENUE).right();
        }
        // De Gemini solo se saben los de Gemini CLI: un cero no diría nada.
        if let Some(n) = s.tokens.filter(|n| self.pref.ver_tokens && (*n > 0 || c != Cual::Gemini)) {
            let g = p.layout_no_wrap(format!("{} tokens hoy", miles(n)), FontId::proportional(12.0), blanco(190));
            if x + ancho - g.size().x > xn + 8.0 {
                let q = Rect::from_min_size(pos2(x + ancho - g.size().x, yt - g.size().y / 2.0), g.size());
                p.galley(q.min, g, TEXTO);
                if self.gesto.is_none() {
                    let de = match c {
                        Cual::Claude => "Claude Code",
                        Cual::ChatGpt => "Codex",
                        Cual::Gemini => "Gemini CLI",
                        Cual::OpenCode => "OpenCode",
                    };
                    ui.interact(q, Id::new(("tokens", nombre(c))), Sense::hover())
                        .on_hover_text(egui::RichText::new(format!("Gastados hoy con {de} en este PC.\nNo cuenta lo que se relee de la memoria caché.")).size(12.0));
                }
            }
        }
        let mut yf = y + TITULO_IA;
        if s.limites.is_empty() {
            let g = p.layout(que_pasa(c, s), FontId::proportional(12.5), blanco(190), ancho);
            p.galley(pos2(x, yf), g, TEXTO);
        }
        for l in &s.limites {
            let n = l.ahora(t);
            let (cb, cn) = tonos(c, n);
            // Sin usar, la cuenta atrás aún no ha empezado.
            let falta = l.renueva.filter(|q| *q > t && n > 0.0 && self.pref.ver_renueva);
            let cifra = if n >= 100.0 { "Agotado".into() } else { format!("{:.0} % {}", self.cifra(n), if self.pref.libre { "libre" } else { "usado" }) };
            p.text(pos2(x + ancho, yf + 8.0), Align2::RIGHT_CENTER, cifra, fuerte(13.0), cn);
            let etiqueta = match falta {
                Some(q) if !amplio => format!("{} · {}", l.nombre, cuanto(q - t)),
                _ => l.nombre.clone(),
            };
            p.galley(pos2(x, yf - 1.0), recortado(p, &etiqueta, FontId::proportional(13.0), blanco(215), ancho - 84.0), TEXTO);
            barra(p, Rect::from_min_size(pos2(x, yf + 18.5), vec2(ancho, if amplio { 6.0 } else { 4.0 })), self.cifra(n), cb);
            if amplio {
                let q = falta.map_or("Sin usar todavía".into(), |q| format!("Se renueva en {} ({})", cuanto(q - t), a_las(q)));
                p.galley(pos2(x, yf + 28.0), recortado(p, &q, FontId::proportional(11.5), TENUE, ancho), TEXTO);
            }
            yf += paso;
        }
    }
}

impl eframe::App for Panel {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &Context, _f: &mut eframe::Frame) {
        if self.salir {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let ppp = ctx.pixels_per_point();
        if let Some(fin) = self.menu.as_mut().and_then(|m| m.elegida()) {
            self.menu = None;
            if let Some(e) = fin {
                self.elegir(e, ctx);
                ctx.request_repaint();
            }
        }
        if self.menu_pedido.swap(false, Ordering::Relaxed) && self.menu.is_none() {
            self.abrir_menu(ctx);
        }
        let u = self.lector.uso();
        self.al_contenido(&u, ppp);
        self.colocar(ctx, ppp);
        self.aparecer(ctx);
        if let Some(mut a) = self.ajustes.take() {
            let antes = (self.pref.a_la_vista().len(), self.pref.encima);
            let r = a.ventana(ctx, &mut self.pref, &u);
            if r.cambio {
                if antes.0 != self.pref.a_la_vista().len() {
                    self.al_numero(ppp);
                }
                if antes.1 != self.pref.encima {
                    self.puesta = None;
                }
                self.guardar();
                ctx.request_repaint();
            }
            if !r.cerrar {
                self.ajustes = Some(a);
            }
        }
        self.nueva.permitir(self.pref.actualizar);
        if self.nueva.hay() && self.sin_usar() {
            self.nueva.poner();
        }
        let t = uso::ahora();

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            if self.oculta {
                return;
            }
            ui.set_opacity(self.alfa * self.alfa * (3.0 - 2.0 * self.alfa));
            let todo = ui.max_rect();
            let r = todo.shrink(AIRE);
            if r.width() < 40.0 || r.height() < 30.0 {
                return;
            }
            // Detrás de todo: arrastrar para mover, tirar de los bordes, clic derecho para el menú.
            let base = ui.interact(todo, Id::new("base"), Sense::click_and_drag());
            let lados = |q: Pos2| -> (i32, i32) {
                let b = 7.0;
                let eje = |v: f32, a: f32, z: f32| if v < a + b { -1 } else if v > z - b { 1 } else { 0 };
                let (mut x, mut y) = (eje(q.x, r.left(), r.right()), eje(q.y, r.top(), r.bottom()));
                // Las esquinas son más generosas.
                let c = 18.0;
                if x != 0 || y != 0 {
                    x = if q.x < r.left() + c { -1 } else if q.x > r.right() - c { 1 } else { x };
                    y = if q.y < r.top() + c { -1 } else if q.y > r.bottom() - c { 1 } else { y };
                }
                (x, y)
            };
            if base.secondary_clicked() {
                self.abrir_menu(ui.ctx());
            }
            let mirar = self.gesto.as_ref().map(|g| g.lados).or_else(|| base.hover_pos().map(lados));
            if let (Some(l), false) = (mirar, self.pref.fijo) {
                let c = match l {
                    (0, 0) if self.gesto.is_some() => CursorIcon::Grabbing,
                    (0, 0) => CursorIcon::Default,
                    (0, _) => CursorIcon::ResizeVertical,
                    (_, 0) => CursorIcon::ResizeHorizontal,
                    (a, b) if a == b => CursorIcon::ResizeNwSe,
                    _ => CursorIcon::ResizeNeSw,
                };
                if c != CursorIcon::Default {
                    ui.ctx().set_cursor_icon(c);
                }
            }
            if base.drag_started_by(egui::PointerButton::Primary) && !self.pref.fijo {
                if let (Some(q), Some(c)) = (ui.input(|i| i.pointer.press_origin()), self.caja) {
                    // Desde donde se pulsó, no desde donde se detectó el arrastre.
                    let raton = (c.x0 + (q.x - AIRE) * ppp, c.y0 + (q.y - AIRE) * ppp);
                    self.gesto = Some(Gesto { raton, caja: c, lados: lados(q) });
                    ui.ctx().request_repaint();
                }
            }
            let pintor = ui.painter().clone();
            self.fondo(&pintor, r);
            if r.height() < BAJO {
                self.compacto(ui, r, &u, t);
            } else {
                self.normal(ui, r, &u, t);
            }
        });
        if !self.oculta || self.menu.is_some() || self.ajustes.is_some() || self.demo {
            self.escondido = Instant::now();
        } else if self.escondido.elapsed() > SUENO && !self.salir {
            A_DORMIR.store(true, Ordering::Relaxed);
            self.salir = true;
            ctx.request_repaint();
        }
        // Quieto casi siempre: lo despiertan los datos, el ratón y el entorno. Los «se renueva en» van por minutos.
        ctx.request_repaint_after(Duration::from_secs(if self.oculta { 5 } else { 20 }));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn textos() {
        assert_eq!((cuanto(30), cuanto(3 * 3600 + 660), cuanto(6 * 86_400 + 7 * 3600)), ("1 min".into(), "3 h 11 min".into(), "6 d 7 h".into()));
        assert_eq!((miles(950), miles(86_300), miles(1_240_000), miles(42_000_000)), ("950".into(), "86 mil".into(), "1,2 M".into(), "42 M".into()));
        assert_eq!(tonos(Cual::Claude, 80.0), (NARANJA, AMBAR));
        assert_eq!(tonos(Cual::ChatGpt, 95.0), (ROJO, ROJO));
    }

    #[test]
    fn que_ia_se_muestran() {
        // De la 0.1, con ChatGPT quitado: se respeta, y Gemini entra porque está instalado.
        let mut p: Preferencias = serde_json::from_str(r#"{"activo":true,"claude":true,"chatgpt":false}"#).unwrap();
        p.completar(|_| true);
        assert_eq!(p.a_la_vista(), [Cual::Claude, Cual::Gemini]);
        assert_eq!(p.servicios.len(), 4);
        // Lo elegido y su orden se conservan.
        p.servicios.reverse();
        let mut q: Preferencias = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        q.completar(|_| true);
        assert_eq!((&q.servicios, q.a_la_vista()), (&p.servicios, vec![Cual::Gemini, Cual::Claude]));
        // Siempre queda una.
        q.alternar(Cual::Gemini);
        q.alternar(Cual::Claude);
        assert_eq!(q.a_la_vista(), [Cual::Claude]);
        // Sin nada instalado, las dos de siempre explican qué hace falta.
        let mut n = Preferencias::default();
        n.completar(|_| false);
        assert_eq!(n.a_la_vista(), [Cual::Claude, Cual::ChatGpt]);
    }

    #[test]
    fn se_reparte_el_sitio() {
        assert_eq!((columnas(284.0, 4), columnas(444.0, 2), columnas(444.0, 4), columnas(864.0, 3)), (1, 2, 2, 3));
        assert_eq!(reparto(&[2, 2], 1), (2.0 * TITULO_IA + ENTRE, 4.0));
        assert_eq!(reparto(&[2, 2, 1, 0], 2), (2.0 * TITULO_IA + ENTRE, 3.0));
        assert_eq!(reparto(&[0], 1), (TITULO_IA + SIN_LIMITES, 0.0));
        assert_eq!(dolares(0.42), "0,42 $");
    }

    const A: Caja = Caja { x0: 84.0, y0: 0.0, x1: 1920.0, y1: 1080.0 };
    fn caja(x: f32, y: f32) -> Caja {
        Caja { x0: x, y0: y, x1: x + 400.0, y1: y + 300.0 }
    }

    #[test]
    fn se_pega_a_los_bordes() {
        let (c, a) = mover(caja(1520.0, 775.0), A, 8.0, 16.0);
        assert_eq!((c.x1, c.y1, a), (1912.0, 1072.0, (1, 1)));
        let (c, a) = mover(caja(80.0, 400.0), A, 8.0, 16.0);
        assert_eq!((c.x0, a.0), (92.0, -1));
        let (c, a) = mover(caja(500.0, 200.0), A, 8.0, 16.0);
        assert_eq!((c, a), (caja(500.0, 200.0), (0, 0)));
    }

    #[test]
    fn nunca_se_sale() {
        for (x, y) in [(-900.0, -900.0), (5000.0, 5000.0), (-900.0, 5000.0), (1700.0, 900.0)] {
            let (c, a) = mover(caja(x, y), A, 8.0, 16.0);
            assert!(c.x0 >= 92.0 && c.y0 >= 8.0 && c.x1 <= 1912.0 && c.y1 <= 1072.0, "{c:?}");
            assert!(a.0 != 0 && a.1 != 0); // queda anclado a esa esquina
        }
        let c = estirar(caja(1300.0, 600.0), (1, 1), (900.0, 900.0), A, 8.0, 10.0, 1.0);
        assert_eq!((c.x1, c.y1), (1912.0, 1072.0));
        let c = estirar(caja(300.0, 200.0), (-1, -1), (-900.0, -900.0), A, 8.0, 10.0, 1.0);
        assert_eq!((c.x0, c.y0), (92.0, 8.0));
    }

    #[test]
    fn estirar_respeta_el_minimo_y_el_lado_contrario() {
        let c = estirar(caja(500.0, 200.0), (-1, 0), (5000.0, 0.0), A, 8.0, 10.0, 1.0);
        assert_eq!((c.x0, c.x1), (900.0 - MIN.x, 900.0));
        let c = estirar(caja(500.0, 200.0), (1, 1), (100.0, -5000.0), A, 8.0, 10.0, 1.0);
        assert_eq!((c.x0, c.x1, c.y1), (500.0, 1000.0, 200.0 + MIN.y));
    }
}
