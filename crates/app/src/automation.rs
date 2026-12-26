//! A janela se confere, se opera e se fotografa sozinha, sem gravar a tela da pessoa.
//!
//! O roteiro são passos separados por `;` ou quebra de linha: `wait 1.5`, `frames 60`,
//! `key cmd+Comma`, `text orquestra`, `paste magnet:?...`, `theme light`, `size 1280x800`,
//! `shot window.png` e `quit`. O fim do roteiro fecha a janela.

use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use eframe::egui::{ColorImage, Context, Event, Key, Modifiers, RawInput, Vec2, ViewportCommand};
use seedpace_core::{Error, Theme};

/// Entre um quadro e outro do filme.
const FRAME_INTERVAL: Duration = Duration::from_millis(100);
/// Sobra para a barra de menus, o título e o Dock quando o tamanho pedido não cabe no monitor.
const MONITOR_MARGIN: Vec2 = Vec2::new(40.0, 170.0);

#[derive(Debug, PartialEq)]
pub enum Step {
    Wait(Duration),
    Frames(u32),
    Press(Modifiers, Key),
    Text(String),
    Paste(String),
    Theme(Theme),
    Size(Vec2),
    Shot(PathBuf),
    Quit,
}

/// # Errors
/// O passo que não foi entendido.
pub fn parse_script(text: &str) -> Result<VecDeque<Step>, String> {
    text.split([';', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(parse_step)
        .collect()
}

fn parse_step(line: &str) -> Result<Step, String> {
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    let rest = rest.trim();
    let invalid = || format!("passo do roteiro não entendido: \"{line}\"");
    let step = match name {
        "wait" => {
            let seconds: f64 = rest.parse().map_err(|_| invalid())?;
            Step::Wait(Duration::try_from_secs_f64(seconds).map_err(|_| invalid())?)
        }
        "frames" => Step::Frames(rest.parse().map_err(|_| invalid())?),
        "key" => {
            let mut parts: Vec<&str> = rest.split('+').collect();
            let key = parts.pop().and_then(Key::from_name).ok_or_else(invalid)?;
            let mut modifiers = Modifiers::NONE;
            for part in parts {
                modifiers |= match part {
                    "cmd" => Modifiers::COMMAND,
                    "shift" => Modifiers::SHIFT,
                    _ => return Err(invalid()),
                };
            }
            Step::Press(modifiers, key)
        }
        "text" if !rest.is_empty() => Step::Text(rest.to_owned()),
        "paste" if !rest.is_empty() => Step::Paste(rest.to_owned()),
        "theme" if rest == "light" => Step::Theme(Theme::Light),
        "theme" if rest == "dark" => Step::Theme(Theme::Dark),
        "size" => {
            let (width, height) = rest.split_once('x').ok_or_else(invalid)?;
            let width: u16 = width.parse().map_err(|_| invalid())?;
            let height: u16 = height.parse().map_err(|_| invalid())?;
            Step::Size(Vec2::new(width.into(), height.into()))
        }
        "shot" if !rest.is_empty() => Step::Shot(rest.into()),
        "quit" if rest.is_empty() => Step::Quit,
        _ => return Err(invalid()),
    };
    Ok(step)
}

/// O que falta para a prova valer. Vazio é sucesso.
#[derive(Clone, Default)]
pub struct Outcome(Arc<Mutex<Option<String>>>);

impl Outcome {
    fn set(&self, missing: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = missing;
    }

    fn missing(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// # Errors
    /// `Engine` com o motivo, inclusive quando a janela fechou antes do fim.
    pub fn check(&self) -> Result<(), Error> {
        self.missing()
            .map_or(Ok(()), |missing| Err(Error::Engine(missing)))
    }
}

pub struct Automation {
    /// `None` é só o filme: a pessoa usa a janela e fecha quando quiser.
    script: Option<VecDeque<Step>>,
    /// Entrada que o próximo quadro recebe como se viesse do teclado.
    input: Vec<Event>,
    /// O tema do roteiro vale só nesta janela; o guardado não muda.
    pub theme: Option<Theme>,
    until: Option<Instant>,
    frames: u32,
    /// Tamanho que espera o zoom novo valer.
    size: Option<Vec2>,
    /// Vira `true` quando a foto pedida é gravada.
    shot: Option<Arc<AtomicBool>>,
    recording: Option<Recording>,
    outcome: Outcome,
}

impl Automation {
    pub fn new(script: Option<VecDeque<Step>>, recording: Option<Recording>) -> Option<Self> {
        if script.is_none() && recording.is_none() {
            return None;
        }
        let outcome = Outcome::default();
        if script.is_some() {
            outcome.set(Some("a janela fechou antes de terminar a prova".to_owned()));
        }
        Some(Self {
            script,
            input: Vec::new(),
            theme: None,
            until: None,
            frames: 0,
            size: None,
            shot: None,
            recording,
            outcome,
        })
    }

    pub fn outcome(&self) -> Outcome {
        self.outcome.clone()
    }

    /// Prova sem pessoa na frente: a janela não toma o foco nem abre diálogo do sistema.
    pub fn unattended(&self) -> bool {
        self.script.is_some()
    }

    pub fn input(&mut self, input: &mut RawInput) {
        // Sem roubar o foco de ninguém, a janela da prova se desenha como se o tivesse.
        input.focused |= self.unattended();
        input.events.append(&mut self.input);
    }

    /// Chamado depois de desenhar cada quadro.
    pub fn frame(&mut self, ctx: &Context) {
        if let Some(recording) = &mut self.recording {
            recording.frame(ctx);
        }
        if self.script.is_none() {
            return;
        }
        // Coberta por outra janela, ela não desenharia e a prova não andaria.
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint();
        if self.waiting() {
            return;
        }
        if let Some(size) = self.size.take() {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            return;
        }
        let Some(step) = self.script.as_mut().and_then(VecDeque::pop_front) else {
            self.quit(ctx);
            return;
        };
        match step {
            Step::Wait(duration) => self.until = Some(Instant::now() + duration),
            Step::Frames(count) => self.frames = count,
            Step::Press(modifiers, key) => {
                let press = |pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                };
                self.input.extend([
                    Event::ModifiersChanged(modifiers),
                    press(true),
                    press(false),
                    Event::ModifiersChanged(Modifiers::NONE),
                ]);
            }
            Step::Text(text) => self.input.push(Event::Text(text)),
            Step::Paste(text) => self.input.push(Event::Paste(text)),
            Step::Theme(theme) => self.theme = Some(theme),
            Step::Size(size) => self.resize(ctx, size),
            Step::Shot(file) => self.shoot(ctx, file),
            Step::Quit => self.quit(ctx),
        }
    }

    fn waiting(&mut self) -> bool {
        if self.frames > 0 {
            self.frames -= 1;
            return true;
        }
        if self.until.is_some_and(|until| Instant::now() < until) {
            return true;
        }
        self.until = None;
        self.shot
            .as_ref()
            .is_some_and(|saved| !saved.load(Ordering::Acquire))
    }

    /// Um tamanho maior que o monitor é desenhado reduzido: a imagem sai com a tela pedida.
    fn resize(&mut self, ctx: &Context, size: Vec2) {
        let zoom = ctx.zoom_factor();
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let fit = monitor.map_or(1.0, |monitor| {
            let free = monitor * zoom - MONITOR_MARGIN;
            (free.x / size.x).min(free.y / size.y).min(1.0)
        });
        // Em passos de 0,05 o tamanho em pixels sai inteiro, e a imagem sai exatamente como pedida.
        let fit = (fit * 20.0).floor() / 20.0;
        ctx.set_zoom_factor(fit);
        // O comando de tamanho usa o zoom em vigor: só no quadro seguinte.
        self.size = Some(size);
        self.frames = 2;
    }

    fn shoot(&mut self, ctx: &Context, file: PathBuf) {
        let saved = Arc::new(AtomicBool::new(false));
        self.shot = Some(saved.clone());
        let outcome = self.outcome.clone();
        let window = ctx.clone();
        // A foto sai no tamanho da interface: "960x600" tem 960 por 600, em qualquer tela.
        let scale = ctx.pixels_per_point();
        ctx.request_screenshot(move |image| {
            if let Err(error) = save(&image, &file, scale) {
                outcome.set(Some(error));
                window.send_viewport_cmd(ViewportCommand::Close);
            }
            saved.store(true, Ordering::Release);
        });
    }

    fn quit(&mut self, ctx: &Context) {
        // Uma foto que falhou já anotou o motivo e fechou a janela.
        self.script = None;
        self.outcome.set(None);
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Grava o que falta do filme. Chamado quando a janela fecha.
    pub fn finish(&mut self) {
        let Some(recording) = self.recording.take() else {
            return;
        };
        if let Err(error) = recording.finish() {
            self.outcome.set(Some(error));
        }
    }
}

/// Quadros em PNG e a lista `frames.txt`, com a duração de cada um, que o ffmpeg junta em vídeo.
pub struct Recording {
    shots: mpsc::Sender<(Instant, Arc<ColorImage>)>,
    writer: JoinHandle<Result<(), String>>,
    last: Option<Instant>,
    in_flight: Arc<AtomicBool>,
}

impl Recording {
    /// # Errors
    /// A pasta que não deu para criar.
    pub fn new(dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        let (shots, incoming) = mpsc::channel::<(Instant, Arc<ColorImage>)>();
        let dir = dir.to_owned();
        Ok(Self {
            shots,
            // Comprimir PNG no quadro travaria a janela que está sendo filmada.
            writer: std::thread::spawn(move || save_recording(&dir, incoming)),
            last: None,
            in_flight: Arc::default(),
        })
    }

    fn frame(&mut self, ctx: &Context) {
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        ctx.request_repaint_after(FRAME_INTERVAL);
        let too_early = self
            .last
            .is_some_and(|last| last.elapsed() < FRAME_INTERVAL);
        if too_early || self.in_flight.swap(true, Ordering::AcqRel) {
            return;
        }
        let now = Instant::now();
        self.last = Some(now);
        let (shots, in_flight) = (self.shots.clone(), self.in_flight.clone());
        ctx.request_screenshot(move |image| {
            shots.send((now, image)).ok();
            in_flight.store(false, Ordering::Release);
        });
    }

    fn finish(self) -> Result<(), String> {
        let Self { shots, writer, .. } = self;
        drop(shots);
        writer
            .join()
            .map_err(|_| "a gravação do filme quebrou".to_owned())?
    }
}

fn save_recording(
    dir: &Path,
    incoming: mpsc::Receiver<(Instant, Arc<ColorImage>)>,
) -> Result<(), String> {
    let mut frames: Vec<(Instant, String)> = Vec::new();
    for (taken_at, image) in incoming {
        let name = format!("frame-{:05}.png", frames.len() + 1);
        // O filme fica nos pontos da tela: quem monta o vídeo escolhe o tamanho.
        save(&image, &dir.join(&name), 1.0)?;
        frames.push((taken_at, name));
    }
    let mut list = String::from("ffconcat version 1.0\n");
    for (position, (taken_at, name)) in frames.iter().enumerate() {
        let shown_for = frames
            .get(position + 1)
            .map_or(FRAME_INTERVAL, |(later, _)| later.duration_since(*taken_at));
        list.push_str(&format!(
            "file {name}\nduration {:.3}\n",
            shown_for.as_secs_f64()
        ));
    }
    let file = dir.join("frames.txt");
    fs::write(&file, list).map_err(|error| format!("{}: {error}", file.display()))
}

/// `scale` é quantos pontos da imagem viram um no arquivo.
fn save(image: &ColorImage, file: &Path, scale: f32) -> Result<(), String> {
    let [width, height] = image.resolution();
    let pixels = image
        .pixels()
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect();
    let full = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
        .ok_or("a imagem da janela veio incompleta")?;
    let scaled = |side: usize| ((side as f32 / scale).round() as u32).max(1);
    let ready = if scale > 1.0 {
        image::imageops::thumbnail(&full, scaled(width), scaled(height))
    } else {
        full
    };
    ready
        .save(file)
        .map_err(|error| format!("{}: {error}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_becomes_steps_and_what_is_not_understood_is_rejected() {
        let parsed = parse_script(
            "# start\nsize 960x600; theme light\n key cmd+Comma ;wait 0.5;shot a b.png;quit",
        );
        let expected = [
            Step::Size(Vec2::new(960.0, 600.0)),
            Step::Theme(Theme::Light),
            Step::Press(Modifiers::COMMAND, Key::Comma),
            Step::Wait(Duration::from_millis(500)),
            Step::Shot("a b.png".into()),
            Step::Quit,
        ];
        assert_eq!(parsed, Ok(expected.into()));
        for invalid in ["key alt+A", "wait -1", "size 10", "shot", "fly"] {
            assert!(parse_script(invalid).is_err(), "{invalid}");
        }
    }
}
