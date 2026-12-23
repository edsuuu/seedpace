//! `--fumaca` e `--print`: a janela se confere e se fotografa sozinha, sem gravar a tela da pessoa.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use correnteza_nucleo::Erro;
use eframe::egui::{ColorImage, Context, ViewportCommand};

const QUADROS_DA_FUMACA: u32 = 60;
/// Dá tempo de a janela ter o tamanho final e as fontes prontas.
const QUADRO_DO_PRINT: u32 = 10;

pub struct Prova {
    quadros: u32,
    ate: u32,
    print: Option<PathBuf>,
    resultado: Resultado,
}

/// O que falta para a prova valer. Vazio é sucesso.
#[derive(Clone)]
pub struct Resultado(Arc<Mutex<Option<String>>>);

impl Resultado {
    fn anotar(&self, falta: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = falta;
    }

    fn falta(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// # Errors
    /// `Motor` com o motivo, inclusive quando a janela fechou antes do fim.
    pub fn conferir(&self) -> Result<(), Erro> {
        self.falta().map_or(Ok(()), |falta| Err(Erro::Motor(falta)))
    }
}

impl Prova {
    pub fn nova(fumaca: bool, print: Option<PathBuf>) -> Option<Self> {
        if !fumaca && print.is_none() {
            return None;
        }
        let resultado = Resultado(Arc::default());
        resultado.anotar(Some("a janela fechou antes de terminar a prova".to_owned()));
        let ate = if fumaca {
            QUADROS_DA_FUMACA
        } else {
            QUADRO_DO_PRINT
        };
        Some(Self {
            quadros: 0,
            ate,
            print,
            resultado,
        })
    }

    pub fn resultado(&self) -> Resultado {
        self.resultado.clone()
    }

    pub fn quadro(&mut self, contexto: &Context) {
        self.quadros += 1;
        if self.quadros < self.ate {
            // Coberta por outra janela, ela não desenharia e a prova não andaria.
            contexto.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            contexto.request_repaint();
            return;
        }
        if self.quadros > self.ate {
            return;
        }
        let Some(arquivo) = self.print.take() else {
            self.resultado.anotar(None);
            contexto.send_viewport_cmd(ViewportCommand::Close);
            return;
        };
        let (resultado, janela) = (self.resultado.clone(), contexto.clone());
        contexto.request_screenshot(move |imagem| {
            resultado.anotar(gravar(&imagem, &arquivo).err());
            janela.send_viewport_cmd(ViewportCommand::Close);
        });
    }
}

fn gravar(imagem: &ColorImage, arquivo: &Path) -> Result<(), String> {
    let [largura, altura] = imagem.resolution();
    let pontos = imagem
        .pixels()
        .iter()
        .flat_map(|ponto| ponto.to_array())
        .collect();
    image::RgbaImage::from_raw(largura as u32, altura as u32, pontos)
        .ok_or("a imagem da janela veio incompleta")?
        .save(arquivo)
        .map_err(|erro| format!("{}: {erro}", arquivo.display()))
}
