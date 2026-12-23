//! Diálogos: adicionar, remover, ajustes e a lista de avisos.

use std::path::{Path, PathBuf};

use correnteza_nucleo::{
    Adicao, Config, Erro, Estado, Fonte, Id, Previa, Resumo, Retrato, Tema, caminho, formato,
};
use egui::{
    Align, Frame, Key, Layout, Modal, Modifiers, RichText, ScrollArea, Spinner, Ui, UiKind, Vec2,
};

use crate::{
    Entrada, JaExistiam, Pedido, Tela,
    arvore::{Arvore, LINHA},
    caminhos::{curto, por_extenso},
    componentes::{self, Peso, botao, caixa, entrada},
    icones,
    tema::{self, ALTURA, Tokens},
};

#[derive(Debug)]
pub(crate) enum Dialogo {
    Remover { apagar: bool },
    Ajustes(Box<Ajustes>),
    Adicionar(Box<Adicionar>),
    Avisos,
}

#[derive(Debug)]
pub(crate) struct Adicionar {
    fonte: Fonte,
    /// `Pedido::Previa` já saiu; só daqui em diante `Entrada::previa` é deste diálogo.
    pedida: bool,
    previa: Option<Result<Box<Lida>, Erro>>,
    pasta: String,
    parado: bool,
    no_topo: bool,
    usar_existentes: bool,
    /// O pedido que está sendo atendido.
    esperando: Option<Adicao>,
    /// A última recusa e o pedido que ela recusou: mudar a pasta ou os arquivos a apaga.
    recusa: Option<(Adicao, Erro)>,
    /// A prévia acabou de chegar e o teclado ainda não foi para o "Adicionar".
    focar: bool,
}

#[derive(Debug)]
struct Lida {
    previa: Previa,
    arvore: Arvore,
    marcados: Vec<bool>,
}

impl Adicionar {
    pub(crate) fn novo(fonte: Fonte, pasta: String) -> Self {
        Self {
            fonte,
            pedida: false,
            previa: None,
            pasta,
            parado: false,
            no_topo: false,
            usar_existentes: false,
            esperando: None,
            recusa: None,
            focar: true,
        }
    }

    pub(crate) fn escolher_pasta(&mut self, pasta: String) {
        self.pasta = pasta;
    }

    fn pedido(&self, lida: &Lida, casa: Option<&Path>) -> Adicao {
        let tudo = lida.marcados.iter().all(|marcado| *marcado);
        let escolhidos = || {
            lida.previa
                .arquivos
                .iter()
                .zip(&lida.marcados)
                .filter(|(_, marcado)| **marcado)
                .map(|(arquivo, _)| arquivo.indice)
                .collect()
        };
        Adicao {
            pasta: por_extenso(casa, self.pasta.trim()),
            arquivos: (!tudo).then(escolhidos),
            parado: self.parado,
            no_topo: self.no_topo,
            usar_existentes: self.usar_existentes,
        }
    }

    /// Cancelar um magnet novo também o tira da lista: quem desistiu não pediu para baixar.
    fn desistir(&self, pedidos: &mut Vec<Pedido>) {
        if matches!(self.fonte, Fonte::Magnet(_)) {
            pedidos.push(Pedido::Desistir(self.fonte.clone()));
        }
    }
}

#[derive(Debug)]
pub(crate) struct Ajustes {
    /// Cópia que a pessoa edita. O tema dela já vale, para ver antes de salvar.
    pub(crate) config: Config,
    antes: Config,
    pasta: String,
    maximo: String,
    descida: String,
    subida: String,
    meta: String,
    porta: String,
    erro: Option<String>,
    esperando: bool,
}

impl Ajustes {
    pub(crate) fn novo(config: &Config, casa: Option<&Path>) -> Self {
        let limite = |limite: Option<u32>| {
            limite.map_or_else(String::new, |limite| formato::bytes(limite.into()))
        };
        Self {
            config: config.clone(),
            antes: config.clone(),
            pasta: curto(casa, &config.pasta_padrao),
            maximo: config.max_baixando.to_string(),
            descida: limite(config.limite_descida),
            subida: limite(config.limite_subida),
            meta: config
                .alvo_ratio
                .map_or_else(String::new, |meta| meta.to_string().replace('.', ",")),
            porta: match config.rede.porta {
                0 => String::new(),
                porta => porta.to_string(),
            },
            erro: None,
            esperando: false,
        }
    }

    pub(crate) fn escolher_pasta(&mut self, pasta: String) {
        self.pasta = pasta;
    }

    /// O que a pessoa digitou, já como configuração. Quem recusa valor fora da faixa é o motor.
    fn ler(&self, casa: Option<&Path>) -> Result<Config, String> {
        let limite = |nome: &str, texto: &str| -> Result<Option<u32>, String> {
            let texto = texto.trim();
            if texto.is_empty() || texto == "0" {
                return Ok(None);
            }
            let bytes = formato::ler_bytes(texto).map_err(|erro| format!("{nome}: {erro}"))?;
            u32::try_from(bytes)
                .map(Some)
                .map_err(|_| format!("{nome}: passa de 4 GiB/s"))
        };
        let mut config = self.config.clone();
        // O texto intocado mantém o caminho como estava, que pode não caber em texto.
        if self.pasta != curto(casa, &self.antes.pasta_padrao) {
            config.pasta_padrao = por_extenso(casa, self.pasta.trim());
        }
        config.max_baixando =
            self.maximo.trim().parse().map_err(|_| {
                "Downloads ao mesmo tempo: digite um número a partir de 1.".to_owned()
            })?;
        config.limite_descida = limite("Limite de descida", &self.descida)?;
        config.limite_subida = limite("Limite de subida", &self.subida)?;
        let meta = self.meta.trim().replace(',', ".");
        config.alvo_ratio = if meta.is_empty() {
            None
        } else {
            let lida = meta.parse().map_err(|_| {
                "Semear até o ratio: digite um número, como 1,5, ou deixe vazio.".to_owned()
            })?;
            Some(lida)
        };
        let porta = self.porta.trim();
        config.rede.porta = if porta.is_empty() {
            0
        } else {
            porta
                .parse()
                .map_err(|_| "Porta: digite um número até 65535, ou deixe vazio.".to_owned())?
        };
        Ok(config)
    }
}

/// O que um diálogo precisa saber do mundo.
struct Contexto<'a> {
    tokens: &'a Tokens,
    entrada: &'a Entrada<'a>,
    casa: Option<&'a Path>,
}

impl Tela {
    pub(crate) fn dialogos(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        dados: &Entrada,
        pedidos: &mut Vec<Pedido>,
    ) {
        self.abrir_da_fila(dados.retrato);
        let Some(mut dialogo) = self.dialogo.take() else {
            return;
        };
        let largura: f32 = match dialogo {
            Dialogo::Remover { .. } => 440.0,
            Dialogo::Ajustes(_) => 536.0,
            Dialogo::Adicionar(_) | Dialogo::Avisos => 560.0,
        };
        // Formulário só fecha por botão ou Esc: um clique fora não pode jogar fora o que foi digitado.
        let formulario = matches!(dialogo, Dialogo::Ajustes(_) | Dialogo::Adicionar(_));
        let esc = formulario && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let casa = self.casa.clone();
        let contexto = Contexto {
            tokens,
            entrada: dados,
            casa: casa.as_deref(),
        };
        let moldura = Frame::new()
            .fill(tokens.superficie)
            .stroke((1.0, tokens.borda_controle))
            .corner_radius(tema::RAIO)
            .inner_margin(24);
        let janela = Modal::new(egui::Id::unique("dialogo"))
            .backdrop_color(tema::CORTINA)
            .frame(moldura)
            .show(ui.ctx(), |ui| {
                ui.set_width(largura.min(ui.ctx().content_rect().width() - 64.0));
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                match &mut dialogo {
                    Dialogo::Remover { apagar } => {
                        self.confirmar_remocao(ui, &contexto, apagar, pedidos)
                    }
                    Dialogo::Ajustes(ajustes) => {
                        desenhar_ajustes(ui, &contexto, ajustes, esc, pedidos)
                    }
                    Dialogo::Adicionar(adicionar) => {
                        desenhar_adicionar(ui, &contexto, adicionar, self.lote, esc, pedidos)
                    }
                    Dialogo::Avisos => lista_de_avisos(ui, &contexto, pedidos),
                }
            });
        // Quando o conteúdo muda de tamanho o egui só o recentraliza no quadro seguinte, e não o pede.
        let tamanho = janela.response.rect.size();
        if tamanho != self.tamanho_do_dialogo {
            self.tamanho_do_dialogo = tamanho;
            ui.ctx().request_repaint();
        }
        let fechou = janela.inner || (!formulario && janela.should_close());
        if !fechou {
            self.dialogo = Some(dialogo);
            return;
        }
        if let Dialogo::Adicionar(adicionar) = &dialogo {
            self.pasta_usada = Some(adicionar.pasta.clone());
        }
        self.dialogo_fechou = true;
        ui.ctx().request_repaint();
    }

    /// O próximo torrent da fila abre quando não há outro diálogo na frente.
    fn abrir_da_fila(&mut self, retrato: &Retrato) {
        if self.dialogo.is_some() {
            return;
        }
        let Some(fonte) = self.fila.pop_front() else {
            self.lote = (0, 0);
            return;
        };
        self.lote.0 += 1;
        let guardada = match fonte {
            Fonte::Pendente(id) => retrato
                .torrents
                .iter()
                .find(|torrent| torrent.id == id)
                .filter(|torrent| !torrent.pasta.as_os_str().is_empty())
                .map(|torrent| curto(self.casa.as_deref(), &torrent.pasta)),
            _ => None,
        };
        let pasta = guardada
            .or_else(|| self.pasta_usada.clone())
            .unwrap_or_else(|| curto(self.casa.as_deref(), &retrato.config.pasta_padrao));
        self.dialogo = Some(Dialogo::Adicionar(Box::new(Adicionar::novo(fonte, pasta))));
    }

    /// Devolve se o diálogo terminou.
    fn confirmar_remocao(
        &mut self,
        ui: &mut Ui,
        contexto: &Contexto,
        apagar: &mut bool,
        pedidos: &mut Vec<Pedido>,
    ) -> bool {
        let Contexto {
            tokens,
            entrada,
            casa,
        } = *contexto;
        let escolhidos: Vec<&Resumo> = self.selecionados(entrada.retrato).collect();
        // Quem estava selecionado pode ter saído da lista com o diálogo aberto.
        let Some(primeiro) = escolhidos.first() else {
            return true;
        };
        let pergunta = match escolhidos.len() {
            1 => "Remover este torrent?".to_owned(),
            quantos => format!("Remover {quantos} torrents?"),
        };
        titulo_do_dialogo(ui, tokens, &pergunta);
        ui.add_space(12.0);
        if escolhidos.len() == 1 {
            linha_cortada(ui, &primeiro.nome, tema::enfase(), tokens.texto);
            ui.add_space(2.0);
            if !primeiro.pasta.as_os_str().is_empty() {
                let pasta = curto(casa, &primeiro.pasta);
                linha_cortada(ui, &pasta, tema::numero(), tokens.texto_2);
            }
            ui.add_space(8.0);
        }
        let sai = if escolhidos.len() == 1 {
            "Ele sai"
        } else {
            "Eles saem"
        };
        let ficam_no_disco = if *apagar {
            "."
        } else {
            ". Os arquivos já baixados ficam na pasta."
        };
        ui.label(RichText::new(format!("{sai} da lista{ficam_no_disco}")).color(tokens.texto_2));
        ui.add_space(12.0);
        let ids: Vec<Id> = escolhidos.iter().map(|torrent| torrent.id).collect();
        let marcou = caixa(ui, tokens, apagar, "Apagar também os arquivos").changed();
        if marcou && *apagar {
            pedidos.push(Pedido::ConferirRemocao(ids.clone()));
        }
        // No quadro do clique, `ja_existiam` ainda é a resposta de antes.
        let ja_existiam = entrada.ja_existiam.filter(|_| !marcou);
        if *apagar {
            ui.add_space(8.0);
            avisar_do_apagar(ui, tokens, casa, ja_existiam);
        }
        ui.add_space(24.0);
        let confirmar = if *apagar {
            "Remover e apagar"
        } else {
            "Remover"
        };
        // Apagar só depois de a pessoa poder ver o que sai e o que fica.
        let pronto = !*apagar || ja_existiam.is_some();
        let (remover, cancelar) = rodape_do_dialogo(ui, tokens, icones::REMOVER, confirmar, pronto);
        if remover {
            self.recado = None;
            pedidos.extend(ids.into_iter().map(|id| Pedido::Remover(id, *apagar)));
        }
        remover || cancelar
    }
}

fn avisar_do_apagar(
    ui: &mut Ui,
    tokens: &Tokens,
    casa: Option<&Path>,
    ja_existiam: Option<&JaExistiam>,
) {
    let Some(JaExistiam { saem, ficam }) = ja_existiam else {
        ui.label(RichText::new("Conferindo os arquivos da pasta…").color(tokens.texto_2));
        return;
    };
    let aviso = "Os arquivos deste torrent serão apagados do disco. Não dá para desfazer.";
    ui.label(RichText::new(aviso).color(tokens.verificando));
    let frases = [
        "arquivo que já estava na pasta também será apagado",
        "arquivos que já estavam na pasta também serão apagados",
    ];
    listar(ui, tokens, casa, saem, frases, tokens.erro);
    let frases = [
        "arquivo que já estava na pasta não foi escolhido e fica",
        "arquivos que já estavam na pasta não foram escolhidos e ficam",
    ];
    listar(ui, tokens, casa, ficam, frases, tokens.texto_2);
}

/// A contagem com a frase e os caminhos. Nada se a lista for vazia.
fn listar(
    ui: &mut Ui,
    tokens: &Tokens,
    casa: Option<&Path>,
    arquivos: &[PathBuf],
    [um, varios]: [&str; 2],
    cor: egui::Color32,
) {
    if arquivos.is_empty() {
        return;
    }
    let frase = if arquivos.len() == 1 { um } else { varios };
    ui.add_space(8.0);
    ui.label(RichText::new(format!("{} {frase}:", arquivos.len())).color(cor));
    ui.add_space(4.0);
    // Altura em linhas inteiras: nada aparece pela metade. Quatro, para as duas listas caberem.
    ScrollArea::vertical()
        .id_salt(um)
        .max_height(4.0 * 18.0)
        .auto_shrink([false, true])
        .show_rows(ui, 18.0, arquivos.len(), |ui, visiveis| {
            for arquivo in &arquivos[visiveis] {
                ui.allocate_ui(Vec2::new(ui.available_width(), 18.0), |ui| {
                    ui.set_height(18.0);
                    linha_cortada(ui, &curto(casa, arquivo), tema::numero(), tokens.texto);
                });
            }
        });
}

fn desenhar_adicionar(
    ui: &mut Ui,
    contexto: &Contexto,
    dialogo: &mut Adicionar,
    (atual, total): (usize, usize),
    esc: bool,
    pedidos: &mut Vec<Pedido>,
) -> bool {
    let Contexto {
        tokens, entrada, ..
    } = *contexto;
    if !dialogo.pedida {
        dialogo.pedida = true;
        pedidos.push(Pedido::Previa(dialogo.fonte.clone()));
    } else if dialogo.previa.is_none() {
        dialogo.previa = entrada.previa.map(|previa| previa.clone().map(ler_previa));
    }
    if let Some(pedido) = &dialogo.esperando
        && let Some(resposta) = entrada.resposta
    {
        match resposta {
            Ok(()) => return true,
            Err(erro) => {
                dialogo.recusa = Some((pedido.clone(), erro.clone()));
                dialogo.esperando = None;
            }
        }
    }

    let titulo = match &dialogo.previa {
        Some(Err(_)) => "Não deu para abrir",
        _ => "Adicionar torrent",
    };
    titulo_do_dialogo(ui, tokens, titulo);
    if total > 1 {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("{atual} de {total}"))
                .font(tema::legenda())
                .color(tokens.texto_2),
        );
    }
    ui.add_space(12.0);
    match dialogo.previa.take() {
        None => esperar_previa(ui, contexto, dialogo, esc, pedidos),
        Some(Err(erro)) => {
            linha_cortada(
                ui,
                &nome_da_fonte(&dialogo.fonte),
                tema::enfase(),
                tokens.texto,
            );
            ui.add_space(8.0);
            texto_de_erro(ui, tokens, &erro.to_string());
            dialogo.previa = Some(Err(erro));
            ui.add_space(24.0);
            let fechar = ui
                .with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let fechar = botao(ui, tokens, Peso::Comum, icones::LIMPAR, "Fechar", false);
                    focar_ao_abrir(ui, &fechar);
                    fechar.clicked()
                })
                .inner;
            if fechar || esc {
                dialogo.desistir(pedidos);
            }
            fechar || esc
        }
        Some(Ok(mut lida)) => {
            let terminou = formulario(ui, contexto, dialogo, &mut lida, esc, pedidos);
            dialogo.previa = Some(Ok(lida));
            terminou
        }
    }
}

fn ler_previa(previa: Previa) -> Box<Lida> {
    let caminhos: Vec<&Path> = previa
        .arquivos
        .iter()
        .map(|arquivo| arquivo.caminho.as_path())
        .collect();
    Box::new(Lida {
        arvore: Arvore::montar(&caminhos),
        marcados: vec![true; previa.arquivos.len()],
        previa,
    })
}

fn nome_da_fonte(fonte: &Fonte) -> String {
    match fonte {
        Fonte::Arquivo(caminho) => caminho.file_name().map_or_else(
            || caminho.display().to_string(),
            |nome| nome.to_string_lossy().into_owned(),
        ),
        Fonte::Magnet(magnet) => magnet.clone(),
        Fonte::Pendente(id) => id.to_string(),
    }
}

fn esperar_previa(
    ui: &mut Ui,
    contexto: &Contexto,
    dialogo: &Adicionar,
    esc: bool,
    pedidos: &mut Vec<Pedido>,
) -> bool {
    let Contexto {
        tokens, entrada, ..
    } = *contexto;
    let magnet = matches!(dialogo.fonte, Fonte::Magnet(_));
    linha_cortada(
        ui,
        &nome_da_fonte(&dialogo.fonte),
        tema::enfase(),
        tokens.texto,
    );
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        // Girar é o sinal de que ainda há trabalho na rede; ler um arquivo é na hora.
        if magnet && !entrada.retrato.config.reduzir_movimento {
            ui.add(Spinner::new().size(16.0).color(tokens.turquesa_texto));
        }
        let espera = if magnet {
            "Buscando a lista de arquivos com os pares. Pode demorar."
        } else {
            "Lendo o torrent…"
        };
        ui.label(RichText::new(espera).color(tokens.texto_2));
    });
    ui.add_space(24.0);
    let (mut cancelar, mut deixar) = (false, false);
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        if magnet {
            let botao_ = botao(
                ui,
                tokens,
                Peso::Comum,
                icones::NA_FILA,
                "Deixar buscando",
                false,
            );
            focar_ao_abrir(ui, &botao_);
            deixar = botao_.clicked();
        }
        let texto = if magnet { "Cancelar busca" } else { "Cancelar" };
        let botao_ = botao(ui, tokens, Peso::Comum, icones::LIMPAR, texto, false);
        focar_ao_abrir(ui, &botao_);
        cancelar = botao_.clicked();
    });
    if cancelar || esc {
        dialogo.desistir(pedidos);
    }
    cancelar || esc || deixar
}

fn formulario(
    ui: &mut Ui,
    contexto: &Contexto,
    dialogo: &mut Adicionar,
    lida: &mut Lida,
    esc: bool,
    pedidos: &mut Vec<Pedido>,
) -> bool {
    let Contexto {
        tokens,
        entrada: dados,
        casa,
    } = *contexto;
    let parado = dialogo.esperando.is_some();
    let largura = ui.available_width();
    linha_cortada(ui, &lida.previa.nome, tema::enfase(), tokens.texto);
    ui.add_space(2.0);
    let quantos = lida.previa.arquivos.len();
    ui.label(
        RichText::new(format!(
            "{} em {quantos} {}",
            formato::bytes(lida.previa.total),
            if quantos == 1 { "arquivo" } else { "arquivos" }
        ))
        .font(tema::legenda())
        .color(tokens.texto_2),
    );
    if ja_na_lista(dados.retrato, lida.previa.id) {
        ui.add_space(2.0);
        ui.label(
            RichText::new("Este torrent já está na lista: adicionar de novo não o duplica.")
                .font(tema::legenda())
                .color(tokens.verificando),
        );
    }
    ui.add_space(12.0);

    ui.add_enabled_ui(!parado, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Salvar em").color(tokens.texto));
            let campo = (ui.available_width() - 112.0).max(80.0);
            entrada(
                ui,
                tokens,
                "Salvar em",
                "Pasta de destino",
                &mut dialogo.pasta,
                campo,
            );
            let escolher = botao(
                ui,
                tokens,
                Peso::Comum,
                icones::ABRIR_PASTA,
                "Escolher…",
                false,
            );
            if escolher.clicked() {
                pedidos.push(Pedido::EscolherPasta);
            }
        });
    });
    ui.add_space(6.0);
    let pasta = por_extenso(casa, dialogo.pasta.trim());
    let mut destino = caminho::destino(&pasta, &lida.previa);
    if lida.previa.raiz.is_none()
        && let Some(unico) = lida.previa.arquivos.first()
    {
        destino = destino.join(&unico.caminho);
    }
    let vai_para = if dialogo.pasta.trim().is_empty() {
        "Escolha a pasta de destino.".to_owned()
    } else {
        format!("Vai para {}", curto(casa, &destino))
    };
    linha_cortada(ui, &vai_para, tema::numero(), tokens.texto_2);
    ui.add_space(12.0);

    let recusa = dialogo
        .recusa
        .clone()
        .filter(|(recusado, _)| {
            let agora = dialogo.pedido(lida, casa);
            (&recusado.pasta, &recusado.arquivos) == (&agora.pasta, &agora.arquivos)
        })
        .map(|(_, erro)| erro);
    if recusa.is_none() {
        dialogo.usar_existentes = false;
    }

    // O que sobra da janela depois do resto do diálogo. O aviso de arquivos existentes ocupa parte.
    let ocupado = if recusa.is_some() { 496.0 } else { 370.0 };
    let altura = (ui.ctx().content_rect().height() - ocupado).clamp(2.0 * LINHA, 9.0 * LINHA);
    ui.add_enabled_ui(!parado, |ui| {
        let mudou = Frame::new()
            .stroke((1.0, tokens.borda))
            .corner_radius(tema::RAIO)
            .inner_margin(4)
            .show(ui, |ui| {
                ui.set_width(largura - 10.0);
                let marcados = &lida.marcados;
                let arquivos = &lida.previa.arquivos;
                lida.arvore.mostrar(
                    ui,
                    tokens,
                    altura,
                    |posicao| marcados[posicao],
                    |dentro| {
                        formato::bytes(
                            dentro
                                .iter()
                                .map(|posicao| arquivos[*posicao].tamanho)
                                .sum(),
                        )
                    },
                )
            })
            .inner;
        if let Some((posicoes, valor)) = mudou {
            for posicao in posicoes {
                lida.marcados[posicao] = valor;
            }
        }
    });
    ui.add_space(6.0);
    let escolhidos = || {
        lida.previa
            .arquivos
            .iter()
            .zip(&lida.marcados)
            .filter(|(_, marcado)| **marcado)
            .map(|(arquivo, _)| arquivo.tamanho)
    };
    let soma = format!(
        "Escolhidos: {} de {quantos}, {} de {}",
        escolhidos().count(),
        formato::bytes(escolhidos().sum()),
        formato::bytes(lida.previa.total)
    );
    let nenhum = escolhidos().count() == 0;
    ui.label(RichText::new(soma).font(tema::legenda()).color(if nenhum {
        tokens.erro
    } else {
        tokens.texto
    }));
    ui.add_space(10.0);
    ui.add_enabled_ui(!parado, |ui| {
        ui.horizontal(|ui| {
            caixa(ui, tokens, &mut dialogo.parado, "Adicionar parado");
            ui.add_space(12.0);
            caixa(ui, tokens, &mut dialogo.no_topo, "No topo da fila");
        });
    });

    if let Some(erro) = &recusa {
        ui.add_space(12.0);
        mostrar_recusa(ui, contexto, erro, &destino, &mut dialogo.usar_existentes);
    }

    ui.add_space(20.0);
    let sem_saida = matches!(
        recusa,
        Some(Erro::ArquivoMaior { .. } | Erro::DestinoDeOutro { .. })
    );
    let falta_confirmar =
        matches!(recusa, Some(Erro::DestinoOcupado { .. })) && !dialogo.usar_existentes;
    let pronto =
        !parado && !nenhum && !dialogo.pasta.trim().is_empty() && !sem_saida && !falta_confirmar;
    let (mut adicionar, mut cancelar) = (false, false);
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let texto = if parado {
            "Adicionando…"
        } else {
            "Adicionar"
        };
        let sim = ui
            .add_enabled_ui(pronto, |ui| {
                botao(ui, tokens, Peso::Principal, icones::ADICIONAR, texto, false)
            })
            .inner;
        let nao = ui
            .add_enabled_ui(!parado, |ui| {
                botao(ui, tokens, Peso::Comum, icones::LIMPAR, "Cancelar", false)
            })
            .inner;
        // Adicionar não sobrescreve nada sem confirmação: pode ser o que o Enter faz.
        if dialogo.focar && pronto {
            sim.request_focus();
            dialogo.focar = false;
        } else {
            focar_ao_abrir(ui, if pronto { &sim } else { &nao });
        }
        adicionar = sim.clicked();
        cancelar = nao.clicked() || (esc && !parado);
    });
    if adicionar {
        let pedido = dialogo.pedido(lida, casa);
        dialogo.esperando = Some(pedido.clone());
        dialogo.recusa = recusa.map(|erro| (pedido.clone(), erro));
        pedidos.push(Pedido::Adicionar(lida.previa.id, pedido));
    }
    if cancelar {
        dialogo.desistir(pedidos);
    }
    cancelar
}

fn ja_na_lista(retrato: &Retrato, id: Id) -> bool {
    retrato.torrents.iter().any(|torrent| {
        torrent.id == id && !torrent.aguarda_escolha && torrent.estado != Estado::BuscandoMetadados
    })
}

fn mostrar_recusa(
    ui: &mut Ui,
    contexto: &Contexto,
    erro: &Erro,
    destino: &Path,
    usar_existentes: &mut bool,
) {
    let Contexto {
        tokens,
        entrada,
        casa,
    } = *contexto;
    let existentes = match erro {
        Erro::DestinoOcupado { existentes } => existentes,
        Erro::ArquivoMaior { caminho } => {
            texto_de_erro(
                ui,
                tokens,
                &format!(
                    "{} já existe e é maior que o do torrent. O Correnteza não corta arquivo seu: escolha outra pasta.",
                    curto(casa, caminho)
                ),
            );
            return;
        }
        Erro::DestinoDeOutro { caminho, de } => {
            let nome = entrada
                .retrato
                .torrents
                .iter()
                .find(|torrent| torrent.id == *de)
                .map_or_else(|| de.to_string(), |torrent| torrent.nome.clone());
            texto_de_erro(
                ui,
                tokens,
                &format!(
                    "{} já é do torrent “{nome}”. Escolha outra pasta.",
                    curto(casa, caminho)
                ),
            );
            return;
        }
        outro => {
            texto_de_erro(ui, tokens, &outro.to_string());
            return;
        }
    };
    Frame::new()
        .stroke((1.0, tokens.verificando))
        .corner_radius(tema::RAIO)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let quantos = existentes.len();
            let explicacao = if quantos == 1 {
                "Já existe 1 arquivo com esse nome no destino:".to_owned()
            } else {
                format!("Já existem {quantos} arquivos com esses nomes no destino:")
            };
            ui.label(RichText::new(explicacao).color(tokens.verificando));
            ui.add_space(4.0);
            // O motor devolve o caminho sem links; o mostrado pode ter vindo digitado com eles.
            ScrollArea::vertical()
                .id_salt("existentes")
                .max_height(48.0)
                .auto_shrink([false, true])
                .show_rows(ui, 16.0, quantos, |ui, visiveis| {
                    for arquivo in &existentes[visiveis] {
                        let relativo = arquivo.strip_prefix(destino).unwrap_or(arquivo);
                        linha_cortada(ui, &curto(casa, relativo), tema::numero(), tokens.texto);
                    }
                });
            ui.add_space(8.0);
            caixa(
                ui,
                tokens,
                usar_existentes,
                "Usar os arquivos que já estão aqui",
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Cada pedaço é conferido; o que não bater é baixado por cima.")
                    .font(tema::legenda())
                    .color(tokens.texto_2),
            );
        });
}

fn desenhar_ajustes(
    ui: &mut Ui,
    contexto: &Contexto,
    ajustes: &mut Ajustes,
    esc: bool,
    pedidos: &mut Vec<Pedido>,
) -> bool {
    let Contexto {
        tokens,
        entrada: dados,
        casa,
    } = *contexto;
    if ajustes.esperando
        && let Some(resposta) = dados.resposta
    {
        ajustes.esperando = false;
        match resposta {
            Ok(()) => return true,
            Err(erro) => ajustes.erro = Some(erro.to_string()),
        }
    }
    titulo_do_dialogo(ui, tokens, "Ajustes");
    ui.add_space(16.0);
    let rotulo = |ui: &mut Ui, texto: &str| {
        let (area, _) = ui.allocate_exact_size(Vec2::new(192.0, ALTURA), egui::Sense::hover());
        let galley = ui
            .painter()
            .layout_no_wrap(texto.to_owned(), tema::corpo(), tokens.texto);
        componentes::texto_centrado(ui, area.left(), area, galley, tokens.texto);
    };
    ui.spacing_mut().interact_size.y = ALTURA;
    ui.horizontal(|ui| {
        rotulo(ui, "Pasta padrão");
        let largura = (ui.available_width() - 112.0).max(80.0);
        entrada(ui, tokens, "Pasta padrão", "", &mut ajustes.pasta, largura);
        let escolher = botao(
            ui,
            tokens,
            Peso::Comum,
            icones::ABRIR_PASTA,
            "Escolher…",
            false,
        );
        focar_ao_abrir(ui, &escolher);
        if escolher.clicked() {
            pedidos.push(Pedido::EscolherPasta);
        }
    });
    for (nome, dica, texto) in [
        ("Downloads ao mesmo tempo", "3", &mut ajustes.maximo),
        (
            "Limite de descida por segundo",
            "sem limite; ex.: 2M",
            &mut ajustes.descida,
        ),
        (
            "Limite de subida por segundo",
            "sem limite; ex.: 500K",
            &mut ajustes.subida,
        ),
        (
            "Semear até o ratio",
            "sem meta; ex.: 1,5",
            &mut ajustes.meta,
        ),
        ("Porta", "sorteada", &mut ajustes.porta),
    ] {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            rotulo(ui, nome);
            entrada(ui, tokens, nome, dica, texto, 168.0);
        });
    }
    ui.add_space(6.0);
    let rede = &mut ajustes.config.rede;
    ui.horizontal(|ui| {
        rotulo(ui, "Descoberta de pares");
        caixa(ui, tokens, &mut rede.dht, "DHT");
        ui.add_space(8.0);
        caixa(ui, tokens, &mut rede.lsd, "Rede local (LSD)");
        ui.add_space(8.0);
        caixa(ui, tokens, &mut rede.upnp, "UPnP no roteador");
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(192.0 + 8.0);
        ui.label(
            RichText::new("Porta e descoberta valem ao reabrir o Correnteza.")
                .font(tema::legenda())
                .color(tokens.texto_2),
        );
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        rotulo(ui, "Aparência");
        let mut claro = ajustes.config.tema == Tema::Claro;
        caixa(ui, tokens, &mut claro, "Tema claro");
        ajustes.config.tema = if claro { Tema::Claro } else { Tema::Escuro };
        ui.add_space(8.0);
        caixa(
            ui,
            tokens,
            &mut ajustes.config.reduzir_movimento,
            "Reduzir movimento",
        );
    });
    if let Some(erro) = &ajustes.erro {
        ui.add_space(12.0);
        texto_de_erro(ui, tokens, erro);
    }
    ui.add_space(24.0);
    let (salvar, cancelar) =
        rodape_do_dialogo(ui, tokens, icones::CONCLUIDO, "Salvar", !ajustes.esperando);
    if salvar {
        match ajustes.ler(casa) {
            Ok(config) => {
                ajustes.erro = None;
                ajustes.esperando = true;
                pedidos.push(Pedido::Configurar(config));
            }
            Err(erro) => ajustes.erro = Some(erro),
        }
    }
    cancelar || esc
}

fn lista_de_avisos(ui: &mut Ui, contexto: &Contexto, pedidos: &mut Vec<Pedido>) -> bool {
    let Contexto {
        tokens, entrada, ..
    } = *contexto;
    titulo_do_dialogo(ui, tokens, "Avisos");
    ui.add_space(12.0);
    if entrada.avisos.is_empty() {
        ui.label(RichText::new("Nenhum aviso.").color(tokens.texto_2));
    }
    ScrollArea::vertical()
        .id_salt("avisos")
        .max_height((ui.ctx().content_rect().height() - 220.0).max(80.0))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for aviso in entrada.avisos.iter().rev() {
                ui.add(egui::Label::new(RichText::new(aviso).color(tokens.texto)).wrap());
                ui.add_space(10.0);
            }
        });
    ui.add_space(16.0);
    let (limpar, fechar) = ui
        .with_layout(Layout::right_to_left(Align::Min), |ui| {
            let fechar = botao(ui, tokens, Peso::Comum, icones::LIMPAR, "Fechar", false);
            focar_ao_abrir(ui, &fechar);
            let limpar = botao(
                ui,
                tokens,
                Peso::Discreto,
                icones::REMOVER,
                "Limpar avisos",
                false,
            );
            (limpar.clicked(), fechar.clicked())
        })
        .inner;
    if limpar {
        pedidos.push(Pedido::LimparAvisos);
    }
    limpar || fechar
}

fn texto_de_erro(ui: &mut Ui, tokens: &Tokens, texto: &str) {
    ScrollArea::vertical()
        .id_salt("erro")
        .max_height(96.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(texto).color(tokens.erro)).wrap());
        });
}

/// Uma linha, cortada no meio se não couber, inteira na dica.
fn linha_cortada(ui: &mut Ui, texto: &str, fonte: egui::FontId, cor: egui::Color32) {
    let largura = ui.available_width();
    let corte = componentes::texto_cortado(ui, texto, fonte, cor, largura);
    let cortado = corte.job.text != texto;
    let resposta = ui.label(corte);
    if cortado {
        resposta.on_hover_text(texto);
    }
}

fn titulo_do_dialogo(ui: &mut Ui, tokens: &Tokens, texto: &str) {
    // O papel de diálogo é do egui, no nó de fora; faltam o nome e o aviso de que o resto espera.
    let janela = ui
        .stack()
        .iter()
        .find(|camada| camada.kind() == Some(UiKind::Modal))
        .map(|camada| camada.unique_id);
    if let Some(janela) = janela {
        ui.ctx().accesskit_node_builder(janela, |no| {
            no.set_label(texto);
            no.set_modal();
        });
    }
    crate::titulo(ui, tokens, texto);
}

/// Devolve se a pessoa confirmou e se cancelou.
fn rodape_do_dialogo(
    ui: &mut Ui,
    tokens: &Tokens,
    icone: char,
    confirmar: &str,
    pronto: bool,
) -> (bool, bool) {
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let sim = ui
            .add_enabled_ui(pronto, |ui| {
                botao(ui, tokens, Peso::Principal, icone, confirmar, false)
            })
            .inner;
        let nao = botao(ui, tokens, Peso::Comum, icones::LIMPAR, "Cancelar", false);
        focar_ao_abrir(ui, &nao);
        (sim.clicked(), nao.clicked())
    })
    .inner
}

/// Põe o teclado dentro do diálogo. Enter sem querer não pode confirmar nada que apague.
fn focar_ao_abrir(ui: &Ui, resposta: &egui::Response) {
    let foco = ui.memory(|memoria| memoria.focused());
    let dentro = foco
        .and_then(|foco| ui.ctx().read_response(foco))
        .is_some_and(|resposta| resposta.layer_id == ui.layer_id());
    if !dentro {
        resposta.request_focus();
    }
}
