//! La ventana de ajustes: qué IA se enseñan y en qué orden, qué datos, y cómo se porta el panel.
//! Todo se aplica al momento.

use crate::panel::{self, color, fuerte, nombre, recortado, Preferencias, AMBAR};
use crate::uso::{Cual, Fallo, Uso, TODOS};
use crate::{blanco, sistema, tono, velo, CRISTAL, TENUE, TEXTO};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Context, CornerRadius, CursorIcon, FontId, Id, Rect, Sense, Stroke, Ui, ViewportBuilder, ViewportClass,
    ViewportCommand, ViewportId, WidgetInfo, WidgetType,
};

const TITULO: &str = "Ajustes de VorzTokens";
const ANCHO: f32 = 420.0;
const ALTO: f32 = 716.0 + FILA;
const MARGEN: f32 = 20.0;
const FILA_IA: f32 = 52.0;
const FILA: f32 = 38.0;

#[derive(Default)]
pub struct Cambios {
    pub cambio: bool,
    pub cerrar: bool,
}

pub struct Ajustes {
    instaladas: Vec<Cual>,
    sitio: egui::Pos2,
    alto: f32,
    vestida: bool,
    delante: u8,
    /// La que se está arrastrando, y a qué distancia de su borde de arriba se cogió.
    cogida: Option<(Cual, f32)>,
}

fn ventana() -> ViewportId {
    ViewportId::from_hash_of("ajustes")
}

impl Ajustes {
    /// La abre, o la trae delante si ya lo estaba.
    pub fn abrir(a: &mut Option<Ajustes>, ctx: &Context) {
        if a.is_some() {
            ctx.send_viewport_cmd_to(ventana(), ViewportCommand::Minimized(false));
            sistema::delante(TITULO);
            return;
        }
        let ppp = ctx.pixels_per_point();
        let alto = ALTO.min(panel::alto_libre(ppp) - 60.0);
        *a = Some(Ajustes {
            instaladas: TODOS.into_iter().filter(|c| c.instalado()).collect(),
            sitio: panel::centro(ANCHO, alto + 32.0, ppp),
            alto,
            vestida: false,
            delante: 0,
            cogida: None,
        });
        ctx.request_repaint();
    }

    pub fn ventana(&mut self, ctx: &Context, pref: &mut Preferencias, u: &Uso) -> Cambios {
        let b = ViewportBuilder::default()
            .with_title(TITULO)
            .with_inner_size([ANCHO, self.alto])
            .with_position(self.sitio)
            .with_resizable(false)
            .with_maximize_button(false);
        let mut r = Cambios::default();
        ctx.show_viewport_immediate(ventana(), b, |ctx, clase| {
            if clase == ViewportClass::Embedded {
                r.cerrar = true;
                return;
            }
            if !self.vestida {
                self.vestida = sistema::vestir(TITULO);
                self.delante = 3;
            }
            // Los primeros fotogramas aún no está a la vista del todo.
            if self.delante > 0 {
                self.delante -= 1;
                sistema::delante(TITULO);
                ctx.request_repaint();
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(tono::oscuro(CRISTAL))).show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    self.contenido(ui, pref, u, &mut r);
                });
            });
            r.cerrar = ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape));
        });
        r
    }

    fn contenido(&mut self, ui: &mut Ui, pref: &mut Preferencias, u: &Uso, r: &mut Cambios) {
        ui.add_space(16.0);
        seccion(ui, "IA que se muestran", Some("Arrastra una fila para cambiar el orden."));
        self.lista(ui, pref, u, r);

        seccion(ui, "Datos", None);
        let z = tarjeta(ui, 4.0 * FILA);
        for (i, (t, v)) in [("Tokens de hoy", &mut pref.ver_tokens), ("Cuándo se renueva", &mut pref.ver_renueva), ("Nombre del plan", &mut pref.ver_plan)].into_iter().enumerate() {
            r.cambio |= opcion(ui, z, i, t, v);
        }
        r.cambio |= gastado_o_libre(ui, fila(z, 3), &mut pref.libre);

        seccion(ui, "Panel", None);
        let z = tarjeta(ui, 5.0 * FILA);
        r.cambio |= opcion(ui, z, 0, "Siempre encima de las demás ventanas", &mut pref.encima);
        r.cambio |= opcion(ui, z, 1, "Bloquear posición y tamaño", &mut pref.fijo);
        let mut arranca = sistema::arranca_con_windows();
        if opcion(ui, z, 2, "Abrir al iniciar Windows", &mut arranca) {
            let _ = sistema::arrancar_con_windows(arranca);
        }
        let mut colores = tono::activo();
        if opcion(ui, z, 3, "Colores del fondo de pantalla", &mut colores) {
            tono::poner(colores);
        }
        r.cambio |= opcion(ui, z, 4, "Actualizar el programa solo", &mut pref.actualizar);
        ui.add_space(12.0);
        let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let g = ui.painter().layout(
            concat!("Versión ", env!("CARGO_PKG_VERSION"), ". Los datos los da el programa oficial de cada IA, con tu sesión. Consultarlos no gasta uso.").into(),
            FontId::proportional(12.0),
            TENUE,
            q.width() - 2.0 * MARGEN,
        );
        ui.painter().galley(q.min + vec2(MARGEN, 0.0), g, TENUE);
        ui.add_space(12.0);
    }

    fn lista(&mut self, ui: &mut Ui, pref: &mut Preferencias, u: &Uso, r: &mut Cambios) {
        let n = pref.servicios.len();
        let z = tarjeta(ui, n as f32 * FILA_IA);
        let raton = ui.input(|i| i.pointer.interact_pos());
        let visibles = pref.a_la_vista().len();
        // La cogida se pinta la última, encima de las demás.
        let mut orden: Vec<usize> = (0..n).collect();
        orden.sort_by_key(|i| self.cogida.is_some_and(|c| c.0 == pref.servicios[*i].cual));
        let mut pasar = None;
        for i in orden {
            let q = pref.servicios[i];
            let c = q.cual;
            let meta = i as f32 * FILA_IA;
            let tiene = self.cogida.filter(|x| x.0 == c);
            let y = match (tiene, raton) {
                (Some((_, d)), Some(m)) => {
                    let y = (m.y - d - z.top()).clamp(0.0, z.height() - FILA_IA);
                    // Al soltarla, vuelve a su sitio desde donde estaba.
                    ui.ctx().animate_value_with_time(Id::new(("fila", nombre(c))), y, 0.0);
                    y
                }
                _ => ui.ctx().animate_value_with_time(Id::new(("fila", nombre(c))), meta, 0.12),
            };
            let f = Rect::from_min_size(pos2(z.left(), z.top() + y), vec2(z.width(), FILA_IA));
            let resp = ui.interact(f, Id::new(("ia", nombre(c))), Sense::drag()).on_hover_cursor(CursorIcon::Grab);
            if resp.drag_started() {
                self.cogida = raton.map(|m| (c, m.y - f.top()));
            }
            if tiene.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                let nuevo = ((y + FILA_IA / 2.0) / FILA_IA) as usize;
                if nuevo != i && nuevo < n {
                    pasar = Some((i, nuevo));
                }
                if resp.drag_stopped() || !ui.input(|i| i.pointer.any_down()) {
                    self.cogida = None;
                }
            }
            let p = ui.painter();
            if tiene.is_some() {
                p.rect_filled(f.shrink2(vec2(4.0, 2.0)), CornerRadius::same(9), Color32::from_rgb(48, 52, 64));
            } else if resp.hovered() {
                p.rect_filled(f.shrink2(vec2(4.0, 2.0)), CornerRadius::same(9), velo(10));
            }
            let cy = f.center().y;
            let vivo = resp.hovered() || tiene.is_some();
            for k in 0..6 {
                p.circle_filled(pos2(f.left() + 15.0 + (k % 2) as f32 * 5.0, cy - 5.0 + (k / 2) as f32 * 5.0), 1.2, blanco(if vivo { 190 } else { 90 }));
            }
            let instalada = self.instaladas.contains(&c);
            p.circle_filled(pos2(f.left() + 38.0, cy), 5.0, color(c).gamma_multiply(if instalada { 1.0 } else { 0.45 }));
            p.text(pos2(f.left() + 54.0, cy - 9.0), Align2::LEFT_CENTER, nombre(c), fuerte(14.0), if instalada { TEXTO } else { blanco(150) });
            let (texto, tono) = estado(c, instalada, u.de(c).fallo);
            let g = recortado(p, texto, FontId::proportional(12.0), tono, f.width() - 54.0 - 70.0);
            p.galley(pos2(f.left() + 54.0, cy + 9.0 - g.size().y / 2.0), g, tono);
            let mut ver = q.ver;
            let unica = q.ver && visibles == 1;
            if interruptor(ui, pos2(f.right() - 34.0, cy), nombre(c), &mut ver, !unica) {
                pref.alternar(c);
                r.cambio = true;
            }
        }
        if let Some((a, b)) = pasar {
            let x = pref.servicios.remove(a);
            pref.servicios.insert(b, x);
            r.cambio = true;
            ui.ctx().request_repaint();
        }
    }
}

/// Qué enseña cada una, o qué le falta.
fn estado(c: Cual, instalada: bool, f: Fallo) -> (&'static str, Color32) {
    if !instalada {
        return (
            match c {
                Cual::Claude => "Necesita Claude Code, que no está en este PC",
                Cual::ChatGpt => "Necesita la app de ChatGPT con Codex",
                Cual::Gemini => "Necesita Antigravity CLI, de Google",
                Cual::OpenCode => "No está en este PC",
            },
            TENUE,
        );
    }
    match (c, f) {
        (_, Fallo::SinSesion) => ("Falta iniciar sesión", AMBAR),
        (_, Fallo::NoResponde) => ("No responde. Se volverá a intentar", AMBAR),
        (Cual::Claude, _) => ("Límites del plan y tokens de Claude Code", TENUE),
        (Cual::ChatGpt, _) => ("Límites y tokens de Codex", TENUE),
        (Cual::Gemini, _) => ("Límites del plan, con Antigravity", TENUE),
        (Cual::OpenCode, _) => ("Tokens y gasto de hoy. No tiene límites", TENUE),
    }
}

// ---------------------------------------------------------------- piezas

fn seccion(ui: &mut Ui, t: &str, nota: Option<&str>) {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), if nota.is_some() { 46.0 } else { 42.0 }), Sense::hover());
    let p = ui.painter();
    match nota {
        Some(n) => {
            p.text(pos2(q.left() + MARGEN, q.top() + 9.0), Align2::LEFT_CENTER, t, fuerte(15.0), TEXTO);
            p.text(pos2(q.left() + MARGEN, q.top() + 29.0), Align2::LEFT_CENTER, n, FontId::proportional(12.5), TENUE);
        }
        None => {
            p.text(pos2(q.left() + MARGEN, q.bottom() - 16.0), Align2::LEFT_CENTER, t, fuerte(15.0), TEXTO);
        }
    }
}

fn tarjeta(ui: &mut Ui, alto: f32) -> Rect {
    let (q, _) = ui.allocate_exact_size(vec2(ui.available_width(), alto), Sense::hover());
    let q = q.shrink2(vec2(MARGEN, 0.0));
    ui.painter().rect_filled(q, CornerRadius::same(12), velo(12));
    q
}

fn fila(z: Rect, i: usize) -> Rect {
    Rect::from_min_size(pos2(z.left(), z.top() + i as f32 * FILA), vec2(z.width(), FILA))
}

fn etiqueta(ui: &Ui, f: Rect, t: &str) {
    ui.painter().text(pos2(f.left() + 16.0, f.center().y), Align2::LEFT_CENTER, t, FontId::proportional(13.5), TEXTO);
}

/// Una fila con interruptor: vale pulsar en toda ella.
fn opcion(ui: &mut Ui, z: Rect, i: usize, t: &str, v: &mut bool) -> bool {
    let f = fila(z, i);
    if i > 0 {
        ui.painter().line_segment([f.left_top() + vec2(16.0, 0.0), f.right_top() - vec2(16.0, 0.0)], Stroke::new(1.0f32, velo(16)));
    }
    etiqueta(ui, f, t);
    let toda = ui.interact(f, Id::new(("fila-opcion", t)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let boton = interruptor(ui, pos2(f.right() - 34.0, f.center().y), t, v, true);
    if toda.clicked() && !boton {
        *v = !*v;
        return true;
    }
    boton
}

fn interruptor(ui: &Ui, c: egui::Pos2, t: &str, v: &mut bool, se_puede: bool) -> bool {
    let q = Rect::from_center_size(c, vec2(38.0, 21.0));
    let resp = ui.interact(q.expand(5.0), Id::new(("interruptor", t)), if se_puede { Sense::click() } else { Sense::hover() });
    let cambia = resp.clicked();
    if cambia {
        *v = !*v;
    }
    let ahora = *v;
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, se_puede, ahora, t));
    let k = ui.ctx().animate_bool_with_time(resp.id, ahora, 0.12);
    let p = ui.painter();
    let mezcla = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k) as u8;
    let a = tono::acento_hondo();
    let fondo = Color32::from_rgb(mezcla(70, a.r()), mezcla(75, a.g()), mezcla(88, a.b()));
    let tenue = if se_puede { 1.0 } else { 0.5 };
    p.rect_filled(q, CornerRadius::same(10), fondo.gamma_multiply(tenue));
    p.circle_filled(pos2(q.left() + 10.5 + 17.0 * k, c.y), 7.5, Color32::WHITE.gamma_multiply(tenue));
    if resp.has_focus() {
        p.rect_stroke(q.expand(2.5), CornerRadius::same(12), Stroke::new(1.5f32, blanco(170)), egui::StrokeKind::Outside);
    }
    if se_puede {
        resp.on_hover_cursor(CursorIcon::PointingHand);
    } else {
        resp.on_hover_text(egui::RichText::new("Tiene que quedar una.").size(12.0));
    }
    cambia
}

fn gastado_o_libre(ui: &mut Ui, f: Rect, libre: &mut bool) -> bool {
    ui.painter().line_segment([f.left_top() + vec2(16.0, 0.0), f.right_top() - vec2(16.0, 0.0)], Stroke::new(1.0f32, velo(16)));
    etiqueta(ui, f, "Porcentaje");
    let ancho = 94.0;
    let todo = Rect::from_min_size(pos2(f.right() - 15.0 - 2.0 * ancho, f.center().y - 13.0), vec2(2.0 * ancho, 26.0));
    ui.painter().rect_filled(todo, CornerRadius::same(8), velo(16));
    let mut cambia = false;
    for (i, t) in ["Lo usado", "Lo que queda"].into_iter().enumerate() {
        let q = Rect::from_min_size(todo.min + vec2(i as f32 * ancho, 0.0), vec2(ancho, 26.0));
        let resp = ui.interact(q, Id::new(("porcentaje", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if resp.clicked() && *libre != (i == 1) {
            *libre = i == 1;
            cambia = true;
        }
        let si = *libre == (i == 1);
        resp.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, si, t));
        if si {
            ui.painter().rect_filled(q.shrink(2.0), CornerRadius::same(7), tono::acento_hondo());
        }
        ui.painter().text(q.center(), Align2::CENTER_CENTER, t, FontId::proportional(12.5), if si { Color32::WHITE } else { blanco(190) });
    }
    cambia
}
