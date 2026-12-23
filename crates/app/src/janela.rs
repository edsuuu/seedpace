//! A janela: desenha a tela com o que a ponte sabe e resolve o que é do sistema.

use std::{path::Path, process::Command, sync::Arc};

use correnteza_tela::{Pedido, Tela};
use eframe::egui;

use crate::{
    ponte::{Ponte, fonte},
    prova::Prova,
};

pub struct Janela<'a> {
    tela: Tela,
    ponte: &'a mut Ponte,
    prova: Option<Prova>,
}

impl<'a> Janela<'a> {
    pub fn nova(
        contexto: &egui::Context,
        ponte: &'a mut Ponte,
        fontes: &[String],
        prova: Option<Prova>,
    ) -> Self {
        ponte.ligar(contexto);
        let mut tela = Tela::default();
        tela.casa = std::env::home_dir().and_then(|casa| casa.canonicalize().ok());
        tela.abrir(fontes.iter().map(|texto| fonte(texto)));
        Self { tela, ponte, prova }
    }

    fn atender(&mut self, pedido: Pedido) {
        // Com roteiro não há quem responda a um diálogo do sistema.
        let sozinha = self.prova.as_ref().is_some_and(Prova::sozinha);
        match pedido {
            Pedido::EscolherTorrents if !sozinha => {
                let escolhidos = rfd::FileDialog::new()
                    .add_filter("Torrent", &["torrent"])
                    .pick_files()
                    .unwrap_or_default();
                self.tela.abrir(
                    escolhidos
                        .into_iter()
                        .map(correnteza_nucleo::Fonte::Arquivo),
                );
            }
            Pedido::EscolherPasta if !sozinha => {
                if let Some(pasta) = rfd::FileDialog::new().pick_folder() {
                    self.tela.escolher_pasta(pasta);
                }
            }
            Pedido::AbrirPasta(pasta) if !sozinha => {
                if let Err(erro) = abrir_pasta(&pasta) {
                    self.ponte.avisar(erro);
                }
            }
            pedido => self.ponte.pedir(pedido),
        }
    }
}

/// Mostra a pasta no gerenciador de arquivos.
fn abrir_pasta(pasta: &Path) -> Result<(), String> {
    if !pasta.is_dir() {
        return Err(format!("a pasta {} não existe", pasta.display()));
    }
    let mut comando = if cfg!(target_os = "macos") {
        let mut comando = Command::new("open");
        // O nome vem do torrent: uma pasta "x.app" seria executada. Com extensão, só é mostrada.
        if pasta.extension().is_some() {
            comando.arg("-R");
        }
        comando
    } else if cfg!(windows) {
        Command::new("explorer")
    } else {
        Command::new("xdg-open")
    };
    let mut filho = comando
        .arg(pasta)
        .spawn()
        .map_err(|erro| format!("não deu para abrir a pasta: {erro}"))?;
    // Sem esperar aqui, para não travar a janela, e sem deixar o processo zumbi.
    std::thread::spawn(move || filho.wait());
    Ok(())
}

impl eframe::App for Janela<'_> {
    fn raw_input_hook(&mut self, _: &egui::Context, entrada: &mut egui::RawInput) {
        if let Some(prova) = &mut self.prova {
            prova.entrada(entrada);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.ponte.receber();
        let mut retrato = self.ponte.retrato();
        if let Some(tema) = self.prova.as_ref().and_then(|prova| prova.tema) {
            Arc::make_mut(&mut retrato).config.tema = tema;
        }
        let pedidos = self.tela.desenhar(ui, &self.ponte.entrada(&retrato));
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
