//! A janela: desenha a tela com o que a ponte sabe e resolve o que é do sistema.

use std::{path::Path, process::Command, sync::Arc};

use eframe::egui;
use seedpace_ui::{Request, Screen};

use crate::{
    automation::Automation,
    bridge::{Bridge, parse_source},
};

pub struct Window<'a> {
    screen: Screen,
    bridge: &'a mut Bridge,
    automation: Option<Automation>,
}

impl<'a> Window<'a> {
    pub fn new(
        ctx: &egui::Context,
        bridge: &'a mut Bridge,
        sources: &[String],
        automation: Option<Automation>,
    ) -> Self {
        bridge.connect(ctx);
        let mut screen = Screen::default();
        screen.home = std::env::home_dir().and_then(|home| seedpace_engine::real_path(&home).ok());
        screen.open(sources.iter().map(|text| parse_source(text)));
        Self {
            screen,
            bridge,
            automation,
        }
    }

    fn handle(&mut self, request: Request) {
        // Com roteiro não há quem responda a um diálogo do sistema.
        let unattended = self.automation.as_ref().is_some_and(Automation::unattended);
        match request {
            Request::PickTorrents if !unattended => {
                let picked = rfd::FileDialog::new()
                    .add_filter("Torrent", &["torrent"])
                    .pick_files()
                    .unwrap_or_default();
                self.screen
                    .open(picked.into_iter().map(seedpace_core::Source::File));
            }
            Request::PickFolder if !unattended => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.screen.folder_picked(dir);
                }
            }
            Request::OpenFolder(dir) if !unattended => {
                if let Err(error) = open_folder(&dir) {
                    self.bridge.notify(error);
                }
            }
            request => self.bridge.request(request),
        }
    }
}

/// Mostra a pasta no gerenciador de arquivos.
fn open_folder(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("a pasta {} não existe", dir.display()));
    }
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        // O nome vem do torrent: uma pasta "x.app" seria executada. Com extensão, só é mostrada.
        if dir.extension().is_some() {
            command.arg("-R");
        }
        command
    } else if cfg!(windows) {
        Command::new("explorer")
    } else {
        Command::new("xdg-open")
    };
    let mut child = command
        .arg(dir)
        .spawn()
        .map_err(|error| format!("não deu para abrir a pasta: {error}"))?;
    // Sem esperar aqui, para não travar a janela, e sem deixar o processo zumbi.
    std::thread::spawn(move || child.wait());
    Ok(())
}

impl eframe::App for Window<'_> {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(automation) = &mut self.automation {
            automation.input(input);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.bridge.receive();
        let mut snapshot = self.bridge.snapshot();
        if let Some(theme) = self
            .automation
            .as_ref()
            .and_then(|automation| automation.theme)
        {
            Arc::make_mut(&mut snapshot).config.theme = theme;
        }
        let requests = self.screen.draw(ui, &self.bridge.frame_data(&snapshot));
        if !requests.is_empty() {
            // O que a tela pediu pode ter mudado o que ela mostra.
            ui.ctx().request_repaint();
        }
        for request in requests {
            self.handle(request);
        }
        if let Some(automation) = &mut self.automation {
            automation.frame(ui.ctx());
        }
    }

    fn on_exit(&mut self) {
        if let Some(automation) = &mut self.automation {
            automation.finish();
        }
    }
}
