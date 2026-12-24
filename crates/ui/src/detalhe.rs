//! O painel do torrent selecionado: o canal grande, o que está acontecendo, os arquivos e os dados.

use std::path::Path;

use egui::{
    Align, Layout, RichText, ScrollArea, Sense, Ui, UiBuilder, Vec2, WidgetInfo, accesskit::Role,
    pos2,
};
use seedpace_core::{Details, FileDetails, Id, Snapshot, Source, State, Summary, formato};

use crate::{
    Entrada, Pedido, Tela,
    arvore::Arvore,
    caminhos::curto,
    canal::{Canais, celulas},
    componentes::{self, Peso, botao},
    icones,
    lista::{estado_mostrado, marca_do_estado, sem_pares},
    tema::{self, ALTURA, Tokens},
};

/// O que o painel guarda entre quadros.
#[derive(Debug, Default)]
pub(crate) struct Painel {
    arvore: Option<(Id, usize, Arvore)>,
    canal: Canais,
    /// Torrent cujo magnet acabou de ser copiado.
    copiado: Option<Id>,
}

impl Tela {
    pub(crate) fn painel(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        entrada: &Entrada,
        pedidos: &mut Vec<Pedido>,
    ) {
        let topo = ui.max_rect();
        ui.painter()
            .hline(topo.x_range(), topo.top() - 8.0, (1.0, tokens.borda));
        self.detalhe.canal.novo_quadro();
        let escolhidos = self.selecao.ids.len();
        let torrent = self
            .selecionados(entrada.retrato)
            .next()
            .filter(|_| escolhidos == 1)
            .cloned();
        let Some(torrent) = torrent else {
            let explicacao = match escolhidos {
                0 => "Selecione um torrent para ver os pedaços e os arquivos.".to_owned(),
                quantos => format!(
                    "{quantos} torrents selecionados. Espaço pausa ou retoma e Delete remove."
                ),
            };
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(explicacao).color(tokens.texto_2));
            });
            return;
        };
        let detalhe = entrada
            .detalhe
            .filter(|(id, _)| *id == torrent.id)
            .map(|(_, detalhe)| detalhe);
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
        self.cabeca(ui, tokens, &torrent, pedidos);
        ui.add_space(4.0);
        frase(ui, tokens, &torrent, entrada.retrato);
        ui.add_space(8.0);
        self.canal_grande(ui, tokens, &torrent, detalhe);
        ui.add_space(8.0);

        let area = ui.available_rect_before_wrap();
        let largura_dos_dados = (area.width() * 0.46).clamp(340.0, 520.0);
        let mut files = area;
        files.max.x -= largura_dos_dados + 16.0;
        let mut dados = area;
        dados.min.x = files.max.x + 16.0;
        ui.scope_builder(UiBuilder::new().max_rect(files), |ui| {
            self.files(ui, tokens, &torrent, detalhe, pedidos);
        });
        ui.scope_builder(UiBuilder::new().max_rect(dados), |ui| {
            self.dados(ui, tokens, &torrent, detalhe);
        });
    }

    /// Nome e o que dá para fazer neste estado.
    fn cabeca(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        pedidos: &mut Vec<Pedido>,
    ) {
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), ALTURA),
            Layout::right_to_left(Align::Center),
            |ui| {
                componentes::em_ordem(ui, |ui| {
                    self.acoes_do_torrent(ui, tokens, torrent, pedidos);
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let largura = ui.available_width();
                    let name = componentes::texto_cortado(
                        ui,
                        &torrent.name,
                        tema::titulo(),
                        tokens.texto,
                        largura,
                    );
                    ui.label(name).on_hover_text(&torrent.name);
                });
            },
        );
    }

    fn acoes_do_torrent(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        pedidos: &mut Vec<Pedido>,
    ) {
        let id = torrent.id;
        if torrent.state == State::FetchingMetadata {
            let cancelar = botao(
                ui,
                tokens,
                Peso::Comum,
                icones::LIMPAR,
                "Cancelar busca",
                false,
            );
            if cancelar.clicked() {
                // Nada foi escrito no disco: não há o que confirmar.
                pedidos.push(Pedido::Remover(id, false));
            }
            return;
        }
        if torrent.awaiting_choice {
            let escolher = botao(
                ui,
                tokens,
                Peso::Principal,
                icones::ADICIONAR,
                "Escolher pasta e arquivos",
                false,
            );
            if escolher.clicked() {
                self.abrir([Source::Pending(id)]);
                ui.ctx().request_repaint();
            }
            return;
        }
        if matches!(torrent.state, State::Queued | State::Downloading) {
            let ordem = torrent.position;
            for (icone, texto, para) in [
                (icones::TOPO, "Para o topo da fila", 0),
                (icones::SUBIR, "Subir na fila", ordem.saturating_sub(1)),
                (icones::DESCER, "Descer na fila", ordem.saturating_add(1)),
            ] {
                if botao(ui, tokens, Peso::Discreto, icone, texto, true).clicked() {
                    pedidos.push(Pedido::MoverNaFila(id, para));
                }
            }
        }
        if !matches!(torrent.state, State::Verifying | State::Failed) {
            let verificar = botao(
                ui,
                tokens,
                Peso::Comum,
                icones::VERIFICANDO,
                "Verificar de novo",
                false,
            );
            if verificar.clicked() {
                pedidos.push(Pedido::Verificar(id));
            }
        }
        if !torrent.dir.as_os_str().is_empty() {
            let abrir = botao(
                ui,
                tokens,
                Peso::Comum,
                icones::ABRIR_PASTA,
                "Abrir pasta",
                false,
            );
            if abrir.clicked() {
                pedidos.push(Pedido::AbrirPasta(torrent.dir.clone()));
            }
        }
        if torrent.state == State::Failed {
            let tentar = botao(
                ui,
                tokens,
                Peso::Principal,
                icones::VERIFICANDO,
                "Tentar de novo",
                false,
            );
            if tentar.clicked() {
                pedidos.push(Pedido::Retomar(id));
            }
        }
    }

    fn canal_grande(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        detalhe: Option<&Details>,
    ) {
        let (area, resposta) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
        let mapa = detalhe.filter(|detalhe| !detalhe.pieces.is_empty());
        let (agua, texto) = match mapa {
            Some(detalhe) => {
                let chegaram = pedacos_no_disco(detalhe);
                let total = detalhe.piece_count;
                (
                    std::borrow::Cow::Borrowed(detalhe.pieces.as_slice()),
                    format!("{chegaram} de {total} pedaços"),
                )
            }
            // Conferindo, com erro ou sem metadados: o motor não tem o mapa.
            None => (
                celulas(torrent),
                if torrent.state == State::FetchingMetadata {
                    "sem a lista de pedaços".to_owned()
                } else {
                    format!(
                        "{} no disco",
                        formato::porcentagem(torrent.downloaded, torrent.size)
                    )
                },
            ),
        };
        let rotulo = ui
            .painter()
            .layout_no_wrap(texto.clone(), tema::numero(), tokens.texto);
        let mut canal = area;
        canal.max.x -= rotulo.size().x + 12.0;
        let reduzir = self.vestida.is_some_and(|(_, reduzir)| reduzir);
        self.detalhe
            .canal
            .desenhar(ui.painter(), canal, torrent, &agua, tokens, reduzir);
        componentes::texto_centrado(
            ui,
            area.right() - rotulo.size().x,
            area,
            rotulo,
            tokens.texto,
        );
        resposta.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &texto));
        ui.ctx().accesskit_node_builder(resposta.id, |no| {
            no.set_min_numeric_value(0.0);
            no.set_max_numeric_value(100.0);
            no.set_numeric_value(f64::from(torrent.progress()) * 100.0);
        });
    }

    fn files(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        detalhe: Option<&Details>,
        pedidos: &mut Vec<Pedido>,
    ) {
        let files = detalhe.map_or(&[][..], |detalhe| &detalhe.files);
        if files.is_empty() {
            let explicacao = match (torrent.state, detalhe) {
                (State::FetchingMetadata, _) => {
                    "A lista de arquivos aparece quando os pares responderem."
                }
                (_, None) => "Lendo os arquivos…",
                _ => "Sem a lista de arquivos deste torrent.",
            };
            ui.label(RichText::new(explicacao).color(tokens.texto_2));
            return;
        }
        let guardada = self
            .detalhe
            .arvore
            .as_ref()
            .is_some_and(|(id, quantos, _)| (*id, *quantos) == (torrent.id, files.len()));
        if !guardada {
            let caminhos: Vec<&Path> = files.iter().map(|arquivo| arquivo.path.as_path()).collect();
            self.detalhe.arvore = Some((torrent.id, files.len(), Arvore::montar(&caminhos)));
        }
        let Some((_, _, arvore)) = &self.detalhe.arvore else {
            return;
        };
        // O motor recusa a troca conferindo, e sem pasta escolhida não há o que trocar.
        let pode_trocar = torrent.state != State::Verifying && !torrent.awaiting_choice;
        let altura = ui.available_height();
        let mudou = ui
            .add_enabled_ui(pode_trocar, |ui| {
                arvore.mostrar(
                    ui,
                    tokens,
                    altura,
                    |posicao| files[posicao].selected,
                    |dentro| nota(files, dentro),
                )
            })
            .inner;
        if let Some((posicoes, valor)) = mudou {
            let escolha = files
                .iter()
                .enumerate()
                .filter(|(posicao, arquivo)| {
                    if posicoes.contains(posicao) {
                        valor
                    } else {
                        arquivo.selected
                    }
                })
                .map(|(_, arquivo)| arquivo.index)
                .collect();
            pedidos.push(Pedido::EscolherArquivos(torrent.id, escolha));
        }
    }

    /// Duas colunas e a pasta por baixo: cabe sem rolar no menor tamanho.
    fn dados(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        detalhe: Option<&Details>,
    ) {
        let conhecido = torrent.state != State::FetchingMetadata;
        let vazio = || "–".to_owned();
        let se_conhecido = |valor: String| if conhecido { valor } else { vazio() };
        let totais = [
            ("Tamanho", se_conhecido(formato::bytes(torrent.size))),
            ("Baixado", se_conhecido(formato::bytes(torrent.downloaded))),
            ("Enviado", formato::bytes(torrent.uploaded)),
            (
                "Ratio",
                se_conhecido(formato::ratio(torrent.uploaded, torrent.size)),
            ),
        ];
        let pieces = detalhe
            .filter(|detalhe| detalhe.piece_count > 0)
            .map(|detalhe| {
                format!(
                    "{} × {}",
                    detalhe.piece_count,
                    formato::bytes(detalhe.piece_size.into())
                )
            });
        let origem = [
            ("Pares", torrent.peers.to_string()),
            (
                "Trackers",
                detalhe.map_or_else(vazio, |detalhe| detalhe.trackers.to_string()),
            ),
            ("Pedaços", pieces.unwrap_or_else(vazio)),
            ("Info hash", torrent.id.to_string()),
        ];
        ScrollArea::vertical()
            .id_salt("dados")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 2.0);
                ui.spacing_mut().interact_size.y = 18.0;
                let toda = ui.available_width() - 8.0;
                // A segunda coluna tem os valores mais compridos.
                ui.horizontal_top(|ui| {
                    for (coluna, largura) in [(totais, toda * 0.44), (origem, toda * 0.56)] {
                        ui.allocate_ui_with_layout(
                            Vec2::new(largura, 80.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(largura);
                                for (name, valor) in coluna {
                                    dado(ui, tokens, name, &valor);
                                }
                            },
                        );
                    }
                });
                if !torrent.dir.as_os_str().is_empty() {
                    dado(
                        ui,
                        tokens,
                        "Pasta",
                        &curto(self.casa.as_deref(), &torrent.dir),
                    );
                }
                let Some(detalhe) = detalhe else { return };
                ui.add_space(6.0);
                let copiado = self.detalhe.copiado == Some(torrent.id);
                let (icone, texto) = if copiado {
                    (icones::CONCLUIDO, "Magnet copiado")
                } else {
                    (icones::COPIAR, "Copiar magnet")
                };
                if botao(ui, tokens, Peso::Comum, icone, texto, false).clicked() {
                    ui.ctx().copy_text(detalhe.magnet.clone());
                    self.detalhe.copiado = Some(torrent.id);
                }
            });
    }
}

fn dado(ui: &mut Ui, tokens: &Tokens, name: &str, valor: &str) {
    ui.horizontal(|ui| {
        let (area, _) = ui.allocate_exact_size(Vec2::new(64.0, 18.0), Sense::hover());
        ui.painter().text(
            pos2(area.left(), area.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            tema::legenda(),
            tokens.texto_2,
        );
        let largura = ui.available_width() - 4.0;
        let corte = componentes::texto_cortado(ui, valor, tema::numero(), tokens.texto, largura);
        let cortado = corte.job.text != valor;
        let resposta = ui.label(corte);
        // O leitor de tela ouve o nome do dado junto com o valor.
        resposta.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {valor}")));
        if cortado {
            resposta.on_hover_text(valor);
        }
    });
}

fn nota(files: &[FileDetails], dentro: &[usize]) -> String {
    let dos = |valor: fn(&FileDetails) -> u64| -> u64 {
        dentro.iter().map(|posicao| valor(&files[*posicao])).sum()
    };
    let size = dos(|arquivo| arquivo.size);
    format!(
        "{}  {}",
        formato::porcentagem(dos(|arquivo| arquivo.downloaded), size),
        formato::bytes(size)
    )
}

/// Com um valor por pedaço, a conta é exata; com o mapa reduzido, é a média das células.
fn pedacos_no_disco(detalhe: &Details) -> u32 {
    let celulas = detalhe.pieces.len();
    if celulas == detalhe.piece_count as usize {
        let cheias = detalhe.pieces.iter().filter(|nivel| **nivel == 255);
        return cheias.count() as u32;
    }
    let agua: u64 = detalhe.pieces.iter().map(|nivel| u64::from(*nivel)).sum();
    (agua * u64::from(detalhe.piece_count) / (celulas.max(1) as u64 * 255)) as u32
}

/// Uma frase sobre o que está acontecendo e o que a pessoa pode fazer.
fn frase(ui: &mut Ui, tokens: &Tokens, torrent: &Summary, retrato: &Snapshot) {
    let (icone, cor) = if sem_pares(torrent) {
        (icones::SEM_PARES, tokens.verificando)
    } else {
        marca_do_estado(torrent.state, tokens)
    };
    let explicacao = explicar(torrent, retrato);
    let mostrado = estado_mostrado(torrent);
    let mut letras = mostrado.chars();
    let state: String = letras
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(letras)
        .collect();
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 18.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            let (area, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            componentes::desenhar_icone(ui, area.center(), icone, cor);
            let cor_do_estado = if torrent.state == State::Failed {
                tokens.error
            } else {
                tokens.texto
            };
            ui.label(
                RichText::new(state)
                    .font(tema::enfase())
                    .color(cor_do_estado),
            );
            let largura = ui.available_width();
            let cor = if torrent.state == State::Failed {
                tokens.error
            } else {
                tokens.texto_2
            };
            let corte =
                componentes::texto_cortado(ui, &explicacao, tema::corpo(), cor, largura - 4.0);
            ui.label(corte).on_hover_text(&explicacao);
        },
    );
}

fn peers(quantos: u32) -> String {
    match quantos {
        1 => "1 par".to_owned(),
        quantos => format!("{quantos} pares"),
    }
}

fn explicar(torrent: &Summary, retrato: &Snapshot) -> String {
    let posicao = torrent.position + 1;
    let ratio = formato::ratio(torrent.uploaded, torrent.size);
    if sem_pares(torrent) {
        return "Segura uma vaga da fila sem receber nada: desça na fila ou pause para liberar."
            .to_owned();
    }
    if torrent.state == State::Failed {
        return torrent.error.clone().unwrap_or_default();
    }
    if torrent.awaiting_choice {
        return "A lista de arquivos chegou. Falta escolher onde salvar e o que baixar.".to_owned();
    }
    match torrent.state {
        State::FetchingMetadata => {
            "Pedindo a lista de arquivos aos pares. Fechar o app não cancela a busca.".to_owned()
        }
        State::Verifying => "Conferindo cada pedaço que já está no disco.".to_owned(),
        State::Downloading => format!(
            "{} de {}, restam {}.",
            formato::velocidade(torrent.down_rate),
            peers(torrent.peers),
            formato::tempo_restante(torrent.eta)
        ),
        State::Seeding => {
            let meta = retrato
                .config
                .ratio_target
                .map_or_else(String::new, |meta| {
                    format!(" de {}", format!("{meta:.2}").replace('.', ","))
                });
            format!(
                "Enviando {} para {}. Ratio {ratio}{meta}.",
                formato::velocidade(torrent.up_rate),
                peers(torrent.peers)
            )
        }
        State::Queued => format!(
            "Posição {posicao}. Começa quando houver vaga: até {} baixam ao mesmo tempo.",
            retrato.config.max_downloading
        ),
        State::Stopped => "Retomar continua de onde parou.".to_owned(),
        State::Completed => format!("Não está enviando. Retomar volta a semear. Ratio {ratio}."),
        State::Failed => String::new(),
    }
}
