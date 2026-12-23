// Protótipo descartável: lista longa, teclado, árvore de acessibilidade e tema próprio no egui 0.38.1, sem abrir janela.
use egui::{accesskit::Role, Align2, Color32, FontId, Key, Rect, Sense, Stroke, Vec2, WidgetInfo};
use egui_kittest::{kittest::{NodeT, Queryable}, Harness};
use std::time::Instant;

struct Linha { nome: String, estado: &'static str, pct: f32, desce: u32, resta: u32 }
struct Tela { linhas: Vec<Linha>, sel: usize, rolar: bool }

const ALT: f32 = 28.0;
const GRAFITE: Color32 = Color32::from_rgb(0x14, 0x18, 0x1c);
const FAIXA: Color32 = Color32::from_rgb(0x1b, 0x21, 0x27);
const TURQ: Color32 = Color32::from_rgb(0x2d, 0xd4, 0xbf);
const TEXTO: Color32 = Color32::from_rgb(0xe6, 0xed, 0xf0);
const FRACO: Color32 = Color32::from_rgb(0x9a, 0xa7, 0xb0);

fn tela(ui: &mut egui::Ui, t: &mut Tela) {
    let n = t.linhas.len();
    // teclado: setas, Home/End, PageUp/PageDown
    let antes = t.sel;
    ui.input(|i| {
        if i.key_pressed(Key::ArrowDown) { t.sel = (t.sel + 1).min(n - 1) }
        if i.key_pressed(Key::ArrowUp) { t.sel = t.sel.saturating_sub(1) }
        if i.key_pressed(Key::PageDown) { t.sel = (t.sel + 20).min(n - 1) }
        if i.key_pressed(Key::PageUp) { t.sel = t.sel.saturating_sub(20) }
        if i.key_pressed(Key::Home) { t.sel = 0 }
        if i.key_pressed(Key::End) { t.sel = n - 1 }
    });
    t.rolar |= antes != t.sel;
    egui::Frame::new().fill(GRAFITE).show(ui, |ui| {
        ui.horizontal(|ui| {
            let _ = ui.button("Adicionar");
            let _ = ui.button("Pausar");
            ui.label(format!("{n} torrents"));
        });
        let larg = ui.available_width();
        let mut area = egui::ScrollArea::vertical().auto_shrink(false);
        if t.rolar {
            // mantém a linha selecionada visível
            let alvo = (t.sel as f32 * ALT - ui.available_height() / 2.0).max(0.0);
            area = area.vertical_scroll_offset(alvo);
            t.rolar = false;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        area.show_rows(ui, ALT, n, |ui, faixa| {
            for i in faixa {
                let l = &t.linhas[i];
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(larg, ALT), Sense::click());
                let sel = i == t.sel;
                resp.widget_info(|| WidgetInfo::selected(Role::Row, true, sel,
                    format!("{}, {}, {:.0}%, {} KiB/s, restam {} min", l.nome, l.estado, l.pct * 100.0, l.desce, l.resta)));
                if resp.clicked() { t.sel = i }
                let p = ui.painter_at(rect);
                if sel { p.rect_filled(rect, 0.0, FAIXA); p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(3.0, ALT)), 0.0, TURQ); }
                if resp.has_focus() { p.rect_stroke(rect.shrink(1.0), 2.0, Stroke::new(2.0, TURQ), egui::StrokeKind::Inside); }
                let y = rect.center().y;
                let f = FontId::proportional(13.0);
                p.text(egui::pos2(rect.left() + 12.0, y), Align2::LEFT_CENTER, &l.nome, f.clone(), TEXTO);
                p.text(egui::pos2(rect.left() + 420.0, y), Align2::LEFT_CENTER, l.estado, f.clone(), if l.estado == "com erro" { Color32::from_rgb(0xff, 0x8a, 0x80) } else { FRACO });
                let barra = Rect::from_min_size(egui::pos2(rect.left() + 540.0, y - 4.0), Vec2::new(200.0, 8.0));
                p.rect_filled(barra, 4.0, Color32::from_rgb(0x2a, 0x33, 0x3b));
                p.rect_filled(Rect::from_min_size(barra.min, Vec2::new(200.0 * l.pct, 8.0)), 4.0, TURQ);
                p.text(egui::pos2(rect.left() + 830.0, y), Align2::RIGHT_CENTER, format!("{} KiB/s", l.desce), FontId::monospace(12.0), TEXTO);
                p.text(egui::pos2(rect.left() + 930.0, y), Align2::RIGHT_CENTER, format!("{} min", l.resta), FontId::monospace(12.0), FRACO);
            }
        });
    });
}

fn main() {
    let saida = std::env::args().nth(1).expect("pasta de saída");
    let estados = ["baixando", "semeando", "parado", "na fila", "verificando", "com erro"];
    let linhas = (0..10_000).map(|i| Linha { nome: format!("conteudo-livre-{i:05}.iso"), estado: estados[i % 6], pct: (i % 101) as f32 / 100.0, desce: (i * 37 % 9000) as u32, resta: (i % 240) as u32 }).collect();
    let mut h = Harness::builder().with_size(Vec2::new(1000.0, 640.0)).with_pixels_per_point(2.0).wgpu()
        .build_ui_state(tela, Tela { linhas, sel: 0, rolar: false });
    h.run();

    // 1. custo por quadro com 10 mil linhas
    let t0 = Instant::now();
    for _ in 0..200 { h.step(); }
    println!("[lista] 10000 linhas, quadro médio {:?} (lógica + layout, sem GPU)", t0.elapsed() / 200);

    // 2. árvore de acessibilidade: só as linhas visíveis, com papel, nome e seleção
    let linhas_ax: Vec<_> = h.query_all_by_role(Role::Row).collect();
    println!("[a11y] nós Row na árvore={} primeiro={:?} selecionado={:?}", linhas_ax.len(), linhas_ax[0].accesskit_node().label(), linhas_ax[0].accesskit_node().is_selected());
    println!("[a11y] botões={}", h.query_all_by_role(Role::Button).count());

    // 3. teclado
    for _ in 0..5 { h.key_press(Key::ArrowDown); h.run(); }
    println!("[teclado] 5x seta para baixo -> sel={}", h.state().sel);
    h.key_press(Key::End); h.run_steps(12);
    let visiveis: Vec<_> = h.query_all_by_role(Role::Row).map(|n| n.accesskit_node().label().unwrap_or_default()).collect();
    println!("[teclado] End -> sel={} visível_na_árvore={}", h.state().sel, visiveis.iter().any(|l| l.starts_with("conteudo-livre-09999")));
    // foco por Tab chega nas linhas
    h.key_press(Key::Home); h.run_steps(12);
    for _ in 0..3 { h.key_press(Key::Tab); h.run(); }
    let foco = h.query_all_by_role(Role::Row).find(|n| n.accesskit_node().is_focused()).map(|n| n.accesskit_node().label());
    println!("[teclado] 3x Tab -> linha com foco={foco:?}");

    // 4. tema próprio renderizado fora da tela
    match h.render() {
        Ok(img) => { let p = format!("{saida}/tela.png"); img.save(&p).unwrap(); println!("[tema] png {}x{} salvo", img.width(), img.height()); }
        Err(e) => println!("[tema] render falhou: {e}"),
    }
}
