//! A janela: desenha a tela com o que a ponte sabe e resolve o que é do sistema.

use std::{path::Path, process::Command, sync::Arc};

use eframe::egui;
use seedpace_ui::{Request, Screen};

use crate::{
    ponte::{Ponte, fonte},
    prova::Prova,
};

pub struct Janela<'a> {
    tela: Screen,
    ponte: &'a mut Ponte,
    prova: Option<Prova>,
}

impl<'a> Janela<'a> {
    pub fn new(
        contexto: &egui::Context,
        ponte: &'a mut Ponte,
        fontes: &[String],
        prova: Option<Prova>,
    ) -> Self {
        ponte.ligar(contexto);
        let mut tela = Screen::default();
        tela.home = std::env::home_dir().and_then(|home| seedpace_engine::real_path(&home).ok());
        tela.open(fontes.iter().map(|text| fonte(text)));
        Self { tela, ponte, prova }
    }

    fn atender(&mut self, pedido: Request) {
        // Com roteiro não há quem responda a um diálogo do sistema.
        let sozinha = self.prova.as_ref().is_some_and(Prova::sozinha);
        match pedido {
            Request::PickTorrents if !sozinha => {
                let escolhidos = rfd::FileDialog::new()
                    .add_filter("Torrent", &["torrent"])
                    .pick_files()
                    .unwrap_or_default();
                self.tela
                    .open(escolhidos.into_iter().map(seedpace_core::Source::File));
            }
            Request::PickFolder if !sozinha => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.tela.folder_picked(dir);
                }
            }
            Request::OpenFolder(dir) if !sozinha => {
                if let Err(error) = abrir_pasta(&dir) {
                    self.ponte.avisar(error);
                }
            }
            pedido => self.ponte.pedir(pedido),
        }
    }
}

/// Mostra a pasta no gerenciador de arquivos.
fn abrir_pasta(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("a pasta {} não existe", dir.display()));
    }
    let mut comando = if cfg!(target_os = "macos") {
        let mut comando = Command::new("open");
        // O nome vem do torrent: uma pasta "x.app" seria executada. Com extensão, só é mostrada.
        if dir.extension().is_some() {
            comando.arg("-R");
        }
        comando
    } else if cfg!(windows) {
        Command::new("explorer")
    } else {
        Command::new("xdg-open")
    };
    let mut filho = comando
        .arg(dir)
        .spawn()
        .map_err(|error| format!("não deu para abrir a pasta: {error}"))?;
    // Sem esperar aqui, para não travar a janela, e sem deixar o processo zumbi.
    std::thread::spawn(move || filho.wait());
    Ok(())
}

impl eframe::App for Janela<'_> {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(prova) = &mut self.prova {
            prova.input(input);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.ponte.receber();
        let mut snapshot = self.ponte.snapshot();
        if let Some(theme) = self.prova.as_ref().and_then(|prova| prova.theme) {
            Arc::make_mut(&mut snapshot).config.theme = theme;
        }
        let pedidos = self.tela.draw(ui, &self.ponte.frame_data(&snapshot));
        if !pedidos.is_empty() {
            // O que a tela pediu pode ter mudado o que ela mostra.
            ui.ctx().request_repaint();
        }
        for pedido in pedidos {
            self.atender(pedido);
        }
        if let Some(prova) = &mut self.prova {
            prova.quadro(ui.ctx());
        }
    }

    fn on_exit(&mut self) {
        if let Some(prova) = &mut self.prova {
            prova.terminar();
        }
    }
}
