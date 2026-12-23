//! Ponte entre o motor, que publica retratos, e a tela, que devolve pedidos.

use std::sync::Arc;

use correnteza_nucleo::Retrato;
use correnteza_tela::{Entrada, Tela};
use eframe::egui;
use tokio::{runtime::Runtime, sync::watch};

use crate::prova::Prova;

pub struct Janela {
    tela: Tela,
    retratos: watch::Receiver<Arc<Retrato>>,
    avisos: Vec<String>,
    prova: Option<Prova>,
}

impl Janela {
    pub fn nova(
        contexto: &egui::Context,
        runtime: &Runtime,
        retratos: watch::Receiver<Arc<Retrato>>,
        prova: Option<Prova>,
    ) -> Self {
        // Só retrato novo ou entrada da pessoa redesenha a janela.
        let (contexto, mut novidades) = (contexto.clone(), retratos.clone());
        runtime.spawn(async move {
            while novidades.changed().await.is_ok() {
                contexto.request_repaint();
            }
        });
        Self {
            tela: Tela::default(),
            retratos,
            avisos: Vec::new(),
            prova,
        }
    }
}

impl eframe::App for Janela {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let retrato = self.retratos.borrow_and_update().clone();
        let entrada = Entrada {
            retrato: &retrato,
            detalhe: None,
            previa: None,
            resposta: None,
            ficam: None,
            avisos: &self.avisos,
        };
        let pedidos = self.tela.desenhar(ui, &entrada);
        for pedido in pedidos {
            self.avisos = vec![format!(
                "esta ação ainda não está ligada ao motor: {pedido:?}"
            )];
        }
        if let Some(prova) = &mut self.prova {
            prova.quadro(ui.ctx());
        }
    }
}
