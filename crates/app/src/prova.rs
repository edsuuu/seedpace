//! A janela se confere, se opera e se fotografa sozinha, sem gravar a tela da pessoa.
//!
//! O roteiro são passos separados por `;` ou quebra de linha: `espera 1.5`, `quadros 60`,
//! `tecla cmd+Comma`, `texto orquestra`, `colar magnet:?...`, `tema claro`, `tamanho 1280x800`,
//! `foto janela.png` e `sair`. O fim do roteiro fecha a janela.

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

use correnteza_nucleo::{Erro, Tema};
use eframe::egui::{ColorImage, Context, Event, Key, Modifiers, RawInput, Vec2, ViewportCommand};

/// Entre um quadro e outro do filme.
const PASSO_DO_FILME: Duration = Duration::from_millis(100);
/// Sobra para a barra de menus, o título e o Dock quando o tamanho pedido não cabe no monitor.
const MARGEM_DO_MONITOR: Vec2 = Vec2::new(40.0, 170.0);

#[derive(Debug, PartialEq)]
pub enum Passo {
    Espera(Duration),
    Quadros(u32),
    Tecla(Modifiers, Key),
    Texto(String),
    Colar(String),
    Tema(Tema),
    Tamanho(Vec2),
    Foto(PathBuf),
    Sair,
}

/// # Errors
/// O passo que não foi entendido.
pub fn ler_roteiro(texto: &str) -> Result<VecDeque<Passo>, String> {
    texto
        .split([';', '\n'])
        .map(str::trim)
        .filter(|linha| !linha.is_empty() && !linha.starts_with('#'))
        .map(ler_passo)
        .collect()
}

fn ler_passo(linha: &str) -> Result<Passo, String> {
    let (nome, resto) = linha.split_once(' ').unwrap_or((linha, ""));
    let resto = resto.trim();
    let ruim = || format!("passo do roteiro não entendido: \"{linha}\"");
    let passo = match nome {
        "espera" => {
            let segundos: f64 = resto.parse().map_err(|_| ruim())?;
            Passo::Espera(Duration::try_from_secs_f64(segundos).map_err(|_| ruim())?)
        }
        "quadros" => Passo::Quadros(resto.parse().map_err(|_| ruim())?),
        "tecla" => {
            let mut partes: Vec<&str> = resto.split('+').collect();
            let tecla = partes.pop().and_then(Key::from_name).ok_or_else(ruim)?;
            let mut modificadores = Modifiers::NONE;
            for parte in partes {
                modificadores |= match parte {
                    "cmd" => Modifiers::COMMAND,
                    "shift" => Modifiers::SHIFT,
                    _ => return Err(ruim()),
                };
            }
            Passo::Tecla(modificadores, tecla)
        }
        "texto" if !resto.is_empty() => Passo::Texto(resto.to_owned()),
        "colar" if !resto.is_empty() => Passo::Colar(resto.to_owned()),
        "tema" if resto == "claro" => Passo::Tema(Tema::Claro),
        "tema" if resto == "escuro" => Passo::Tema(Tema::Escuro),
        "tamanho" => {
            let (largura, altura) = resto.split_once('x').ok_or_else(ruim)?;
            let largura: u16 = largura.parse().map_err(|_| ruim())?;
            let altura: u16 = altura.parse().map_err(|_| ruim())?;
            Passo::Tamanho(Vec2::new(largura.into(), altura.into()))
        }
        "foto" if !resto.is_empty() => Passo::Foto(resto.into()),
        "sair" if resto.is_empty() => Passo::Sair,
        _ => return Err(ruim()),
    };
    Ok(passo)
}

/// O que falta para a prova valer. Vazio é sucesso.
#[derive(Clone, Default)]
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

pub struct Prova {
    /// `None` é só o filme: a pessoa usa a janela e fecha quando quiser.
    roteiro: Option<VecDeque<Passo>>,
    /// Entrada que o próximo quadro recebe como se viesse do teclado.
    entrada: Vec<Event>,
    /// O tema do roteiro vale só nesta janela; o guardado não muda.
    pub tema: Option<Tema>,
    ate: Option<Instant>,
    quadros: u32,
    /// Tamanho que espera o zoom novo valer.
    tamanho: Option<Vec2>,
    /// Vira `true` quando a foto pedida é gravada.
    foto: Option<Arc<AtomicBool>>,
    filme: Option<Filme>,
    resultado: Resultado,
}

impl Prova {
    pub fn nova(roteiro: Option<VecDeque<Passo>>, filme: Option<Filme>) -> Option<Self> {
        if roteiro.is_none() && filme.is_none() {
            return None;
        }
        let resultado = Resultado::default();
        if roteiro.is_some() {
            resultado.anotar(Some("a janela fechou antes de terminar a prova".to_owned()));
        }
        Some(Self {
            roteiro,
            entrada: Vec::new(),
            tema: None,
            ate: None,
            quadros: 0,
            tamanho: None,
            foto: None,
            filme,
            resultado,
        })
    }

    pub fn resultado(&self) -> Resultado {
        self.resultado.clone()
    }

    /// Prova sem pessoa na frente: a janela não toma o foco nem abre diálogo do sistema.
    pub fn sozinha(&self) -> bool {
        self.roteiro.is_some()
    }

    pub fn entrada(&mut self, entrada: &mut RawInput) {
        // Sem roubar o foco de ninguém, a janela da prova se desenha como se o tivesse.
        entrada.focused |= self.sozinha();
        entrada.events.append(&mut self.entrada);
    }

    /// Chamado depois de desenhar cada quadro.
    pub fn quadro(&mut self, contexto: &Context) {
        if let Some(filme) = &mut self.filme {
            filme.quadro(contexto);
        }
        if self.roteiro.is_none() {
            return;
        }
        // Coberta por outra janela, ela não desenharia e a prova não andaria.
        contexto.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        contexto.request_repaint();
        if self.esperando() {
            return;
        }
        if let Some(tamanho) = self.tamanho.take() {
            contexto.send_viewport_cmd(ViewportCommand::InnerSize(tamanho));
            return;
        }
        let Some(passo) = self.roteiro.as_mut().and_then(VecDeque::pop_front) else {
            self.sair(contexto);
            return;
        };
        match passo {
            Passo::Espera(quanto) => self.ate = Some(Instant::now() + quanto),
            Passo::Quadros(quantos) => self.quadros = quantos,
            Passo::Tecla(modificadores, tecla) => {
                let apertar = |pressed| Event::Key {
                    key: tecla,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: modificadores,
                };
                self.entrada.extend([
                    Event::ModifiersChanged(modificadores),
                    apertar(true),
                    apertar(false),
                    Event::ModifiersChanged(Modifiers::NONE),
                ]);
            }
            Passo::Texto(texto) => self.entrada.push(Event::Text(texto)),
            Passo::Colar(texto) => self.entrada.push(Event::Paste(texto)),
            Passo::Tema(tema) => self.tema = Some(tema),
            Passo::Tamanho(tamanho) => self.redimensionar(contexto, tamanho),
            Passo::Foto(arquivo) => self.fotografar(contexto, arquivo),
            Passo::Sair => self.sair(contexto),
        }
    }

    fn esperando(&mut self) -> bool {
        if self.quadros > 0 {
            self.quadros -= 1;
            return true;
        }
        if self.ate.is_some_and(|ate| Instant::now() < ate) {
            return true;
        }
        self.ate = None;
        self.foto
            .as_ref()
            .is_some_and(|gravada| !gravada.load(Ordering::Acquire))
    }

    /// Um tamanho maior que o monitor é desenhado reduzido: a imagem sai com a tela pedida.
    fn redimensionar(&mut self, contexto: &Context, tamanho: Vec2) {
        let zoom = contexto.zoom_factor();
        let monitor = contexto.input(|i| i.viewport().monitor_size);
        let cabe = monitor.map_or(1.0, |monitor| {
            let livre = monitor * zoom - MARGEM_DO_MONITOR;
            (livre.x / tamanho.x).min(livre.y / tamanho.y).min(1.0)
        });
        // Em passos de 0,05 o tamanho em pixels sai inteiro, e a imagem sai exatamente como pedida.
        let cabe = (cabe * 20.0).floor() / 20.0;
        contexto.set_zoom_factor(cabe);
        // O comando de tamanho usa o zoom em vigor: só no quadro seguinte.
        self.tamanho = Some(tamanho);
        self.quadros = 2;
    }

    fn fotografar(&mut self, contexto: &Context, arquivo: PathBuf) {
        let gravada = Arc::new(AtomicBool::new(false));
        self.foto = Some(gravada.clone());
        let resultado = self.resultado.clone();
        let janela = contexto.clone();
        // A foto sai no tamanho da interface: "960x600" tem 960 por 600, em qualquer tela.
        let escala = contexto.pixels_per_point();
        contexto.request_screenshot(move |imagem| {
            if let Err(erro) = gravar(&imagem, &arquivo, escala) {
                resultado.anotar(Some(erro));
                janela.send_viewport_cmd(ViewportCommand::Close);
            }
            gravada.store(true, Ordering::Release);
        });
    }

    fn sair(&mut self, contexto: &Context) {
        // Uma foto que falhou já anotou o motivo e fechou a janela.
        self.roteiro = None;
        self.resultado.anotar(None);
        contexto.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Grava o que falta do filme. Chamado quando a janela fecha.
    pub fn terminar(&mut self) {
        let Some(filme) = self.filme.take() else {
            return;
        };
        if let Err(erro) = filme.terminar() {
            self.resultado.anotar(Some(erro));
        }
    }
}

/// Quadros em PNG e a lista `quadros.txt`, com a duração de cada um, que o ffmpeg junta em vídeo.
pub struct Filme {
    fotos: mpsc::Sender<(Instant, Arc<ColorImage>)>,
    gravacao: JoinHandle<Result<(), String>>,
    ultimo: Option<Instant>,
    a_caminho: Arc<AtomicBool>,
}

impl Filme {
    /// # Errors
    /// A pasta que não deu para criar.
    pub fn novo(pasta: &Path) -> Result<Self, String> {
        fs::create_dir_all(pasta).map_err(|erro| format!("{}: {erro}", pasta.display()))?;
        let (fotos, chegam) = mpsc::channel::<(Instant, Arc<ColorImage>)>();
        let pasta = pasta.to_owned();
        Ok(Self {
            fotos,
            // Comprimir PNG no quadro travaria a janela que está sendo filmada.
            gravacao: std::thread::spawn(move || gravar_filme(&pasta, chegam)),
            ultimo: None,
            a_caminho: Arc::default(),
        })
    }

    fn quadro(&mut self, contexto: &Context) {
        contexto.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        contexto.request_repaint_after(PASSO_DO_FILME);
        let cedo = self
            .ultimo
            .is_some_and(|ultimo| ultimo.elapsed() < PASSO_DO_FILME);
        if cedo || self.a_caminho.swap(true, Ordering::AcqRel) {
            return;
        }
        let agora = Instant::now();
        self.ultimo = Some(agora);
        let (fotos, a_caminho) = (self.fotos.clone(), self.a_caminho.clone());
        contexto.request_screenshot(move |imagem| {
            fotos.send((agora, imagem)).ok();
            a_caminho.store(false, Ordering::Release);
        });
    }

    fn terminar(self) -> Result<(), String> {
        let Self {
            fotos, gravacao, ..
        } = self;
        drop(fotos);
        gravacao
            .join()
            .map_err(|_| "a gravação do filme quebrou".to_owned())?
    }
}

fn gravar_filme(
    pasta: &Path,
    chegam: mpsc::Receiver<(Instant, Arc<ColorImage>)>,
) -> Result<(), String> {
    let mut quadros: Vec<(Instant, String)> = Vec::new();
    for (quando, imagem) in chegam {
        let nome = format!("quadro-{:05}.png", quadros.len() + 1);
        // O filme fica nos pontos da tela: quem monta o vídeo escolhe o tamanho.
        gravar(&imagem, &pasta.join(&nome), 1.0)?;
        quadros.push((quando, nome));
    }
    let mut lista = String::from("ffconcat version 1.0\n");
    for (posicao, (quando, nome)) in quadros.iter().enumerate() {
        let dura = quadros
            .get(posicao + 1)
            .map_or(PASSO_DO_FILME, |(depois, _)| depois.duration_since(*quando));
        lista.push_str(&format!(
            "file {nome}\nduration {:.3}\n",
            dura.as_secs_f64()
        ));
    }
    let arquivo = pasta.join("quadros.txt");
    fs::write(&arquivo, lista).map_err(|erro| format!("{}: {erro}", arquivo.display()))
}

/// `escala` é quantos pontos da imagem viram um no arquivo.
fn gravar(imagem: &ColorImage, arquivo: &Path, escala: f32) -> Result<(), String> {
    let [largura, altura] = imagem.resolution();
    let pontos = imagem
        .pixels()
        .iter()
        .flat_map(|ponto| ponto.to_array())
        .collect();
    let inteira = image::RgbaImage::from_raw(largura as u32, altura as u32, pontos)
        .ok_or("a imagem da janela veio incompleta")?;
    let menor = |lado: usize| ((lado as f32 / escala).round() as u32).max(1);
    let pronta = if escala > 1.0 {
        image::imageops::thumbnail(&inteira, menor(largura), menor(altura))
    } else {
        inteira
    };
    pronta
        .save(arquivo)
        .map_err(|erro| format!("{}: {erro}", arquivo.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roteiro_vira_passos_e_o_que_nao_entende_e_recusado() {
        let lido = ler_roteiro(
            "# começo\ntamanho 960x600; tema claro\n tecla cmd+Comma ;espera 0.5;foto a b.png;sair",
        );
        let esperado = [
            Passo::Tamanho(Vec2::new(960.0, 600.0)),
            Passo::Tema(Tema::Claro),
            Passo::Tecla(Modifiers::COMMAND, Key::Comma),
            Passo::Espera(Duration::from_millis(500)),
            Passo::Foto("a b.png".into()),
            Passo::Sair,
        ];
        assert_eq!(lido, Ok(esperado.into()));
        for ruim in ["tecla alt+A", "espera -1", "tamanho 10", "foto", "voar"] {
            assert!(ler_roteiro(ruim).is_err(), "{ruim}");
        }
    }
}
