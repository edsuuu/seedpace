//! Interface do Correnteza: função do [`Retrato`] que devolve [`Pedido`]s.

pub mod canal;
pub mod componentes;
pub mod icones;
mod lista;
pub mod tema;

use std::path::PathBuf;

use correnteza_nucleo::{
    Adicao, Config, Detalhe, Erro, Estado, Fonte, Id, Previa, Resumo, Retrato, Tema, formato,
};
use egui::{
    Align, Event, FocusDirection, Frame, Key, Layout, Modal, Modifiers, Panel, RichText,
    ScrollArea, Sense, Ui, UiBuilder, UiKind, Vec2, ViewportCommand, WidgetInfo, accesskit::Role,
    containers::scroll_area,
};

use canal::Canais;
use componentes::{Peso, aba, aviso, botao, caixa, campo};
use lista::{Linha, Ordem, Selecao};
use tema::{ALTURA, Tokens};

/// Tudo que a tela mostra num quadro.
pub struct Entrada<'a> {
    pub retrato: &'a Retrato,
    /// Do torrent pedido por `Pedido::Detalhar`.
    pub detalhe: Option<&'a Detalhe>,
    /// Resposta do último `Pedido::Previa`.
    pub previa: Option<&'a Result<Previa, Erro>>,
    /// Erro do último `Pedido::Adicionar`.
    pub recusa: Option<&'a Erro>,
    pub avisos: &'a [String],
}

/// O que a pessoa pediu. Quem atende é o `app`.
#[derive(Clone, Debug, PartialEq)]
pub enum Pedido {
    Previa(Fonte),
    Adicionar(Id, Adicao),
    Pausar(Id),
    Retomar(Id),
    /// Verdadeiro apaga também os arquivos.
    Remover(Id, bool),
    EscolherArquivos(Id, Vec<usize>),
    Verificar(Id),
    MoverNaFila(Id, u32),
    Configurar(Config),
    Detalhar(Option<Id>),
    EscolherPasta,
    EscolherTorrents,
    AbrirPasta(PathBuf),
}

/// Só o que é da interface: seleção, ordenação, filtro e diálogo aberto.
#[derive(Debug, Default)]
pub struct Tela {
    fontes_prontas: bool,
    /// Tema e "reduzir movimento" já aplicados ao egui.
    vestida: Option<(Tema, bool)>,
    filtro: String,
    estado: Option<Estado>,
    ordem: Ordem,
    selecao: Selecao,
    vista: Vista,
    canais: Canais,
    rolagem: Rolagem,
    dialogo: Option<Dialogo>,
    /// O diálogo fechou e o foco ainda não voltou para a lista.
    dialogo_fechou: bool,
    /// Recado da própria tela, até a próxima ação.
    recado: Option<String>,
}

#[derive(Debug)]
enum Dialogo {
    Remover,
    /// Cópia do que a pessoa já mudou, enquanto o motor não publica.
    Ajustes(Config),
}

/// Lista filtrada e ordenada. Só é refeita quando a chave muda: ordenar 10.000 nomes a cada
/// quadro custaria mais que desenhar.
#[derive(Debug, Default)]
struct Vista {
    chave: Option<(u64, usize, String, Option<Estado>, Ordem)>,
    posicoes: Vec<usize>,
    ids: Vec<Id>,
    /// Quantos torrents em cada aba, sem o filtro por nome.
    contas: [usize; ABAS.len()],
}

#[derive(Debug, Default)]
struct Rolagem {
    atual: f32,
    altura: f32,
    /// Linha que o teclado levou para fora da vista.
    mostrar: Option<usize>,
}

/// Abaixo disto a lateral mostra só ícone e conta, para o nome do torrent caber.
const JANELA_LARGA: f32 = 1100.0;

const ABAS: [(&str, Option<Estado>); 9] = [
    ("Todos", None),
    ("Baixando", Some(Estado::Baixando)),
    ("Semeando", Some(Estado::Semeando)),
    ("Na fila", Some(Estado::NaFila)),
    ("Verificando", Some(Estado::Verificando)),
    ("Metadados", Some(Estado::BuscandoMetadados)),
    ("Parados", Some(Estado::Parado)),
    ("Concluídos", Some(Estado::Concluido)),
    ("Com erro", Some(Estado::ComErro)),
];

fn id_do_filtro() -> egui::Id {
    egui::Id::unique("filtro-da-lista")
}

fn pode_pausar(estado: Estado) -> bool {
    matches!(
        estado,
        Estado::Baixando | Estado::Semeando | Estado::Verificando | Estado::NaFila
    )
}

fn pode_retomar(torrent: &Resumo) -> bool {
    matches!(
        torrent.estado,
        Estado::Parado | Estado::Concluido | Estado::ComErro
    ) && !torrent.aguarda_escolha
}

impl Tela {
    pub fn desenhar(&mut self, ui: &mut Ui, entrada: &Entrada) -> Vec<Pedido> {
        let config = match &self.dialogo {
            Some(Dialogo::Ajustes(config)) => config.clone(),
            _ => entrada.retrato.config.clone(),
        };
        let vestida = (config.tema, config.reduzir_movimento);
        if self.vestida != Some(vestida) {
            tema::aplicar(ui.ctx(), vestida.0, vestida.1);
            self.vestida = Some(vestida);
            ui.ctx().request_discard("tema novo");
        }
        if !self.fontes_prontas {
            // As famílias só existem no próximo passo; texto com elas agora seria pânico.
            tema::instalar_fontes(ui.ctx());
            self.fontes_prontas = true;
            ui.ctx().request_discard("fontes novas");
            return Vec::new();
        }

        let tokens = tema::tokens(config.tema);
        let mut pedidos = Vec::new();
        self.atualizar_vista(entrada.retrato);
        // O egui só libera o foco atrás do diálogo um quadro depois de ele sumir.
        if self.dialogo_fechou && ui.ctx().memory(|m| m.top_modal_layer().is_none()) {
            self.dialogo_fechou = false;
            // Com a seleção vazia, focar selecionaria o vizinho de quem acabou de ser removido.
            if !self.selecao.ids.is_empty() {
                self.voltar_ao_cursor(ui.ctx());
            }
        }
        if self.dialogo.is_none() {
            self.teclado(ui, entrada.retrato, &mut pedidos);
        }
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, tokens.fundo);
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        let faixa = |altura: f32, vertical: i8| {
            (
                altura,
                Frame::new()
                    .fill(tokens.fundo)
                    .inner_margin(tema::margem(12, vertical)),
            )
        };
        let (altura, moldura) = faixa(48.0, 10);
        Panel::top("acoes")
            .exact_size(altura)
            .resizable(false)
            .frame(moldura)
            .show(ui, |ui| self.acoes(ui, tokens, entrada, &mut pedidos));
        let (altura, moldura) = faixa(32.0, 0);
        Panel::bottom("rodape")
            .exact_size(altura)
            .resizable(false)
            .frame(moldura)
            .show(ui, |ui| self.rodape(ui, tokens, entrada));
        let larga = area.width() >= JANELA_LARGA;
        Panel::left("estados")
            .exact_size(if larga { 188.0 } else { 72.0 })
            .resizable(false)
            .frame(Frame::new().fill(tokens.fundo).inner_margin(8))
            .show(ui, |ui| self.lateral(ui, tokens, !larga));
        egui::CentralPanel::default()
            .frame(Frame::new().fill(tokens.superficie))
            .show(ui, |ui| self.centro(ui, tokens, entrada, &mut pedidos));

        self.dialogos(ui, tokens, entrada.retrato, &mut pedidos);
        pedidos
    }

    fn atualizar_vista(&mut self, retrato: &Retrato) {
        let chave = Some((
            retrato.serie,
            retrato.torrents.len(),
            self.filtro.clone(),
            self.estado,
            self.ordem,
        ));
        if self.vista.chave == chave {
            return;
        }
        let posicoes = lista::vista(&retrato.torrents, &self.filtro, self.estado, self.ordem);
        let ids: Vec<Id> = posicoes
            .iter()
            .map(|posicao| retrato.torrents[*posicao].id)
            .collect();
        let mut contas = [0; ABAS.len()];
        for torrent in &retrato.torrents {
            for (conta, (_, estado)) in contas.iter_mut().zip(ABAS) {
                *conta += usize::from(estado.is_none_or(|estado| estado == torrent.estado));
            }
        }
        self.selecao.conferir(&self.vista.ids, &ids);
        self.vista = Vista {
            chave,
            posicoes,
            ids,
            contas,
        };
    }

    fn teclado(&mut self, ui: &Ui, retrato: &Retrato, pedidos: &mut Vec<Pedido>) {
        let contexto = ui.ctx();
        let comando = |tecla| contexto.input_mut(|i| i.consume_key(Modifiers::COMMAND, tecla));
        if comando(Key::O) {
            pedidos.push(Pedido::EscolherTorrents);
        }
        if comando(Key::Comma) {
            self.dialogo = Some(Dialogo::Ajustes(retrato.config.clone()));
            return;
        }
        if comando(Key::F) {
            contexto.memory_mut(|memoria| memoria.request_focus(id_do_filtro()));
            return;
        }
        if contexto.text_edit_focused() {
            return;
        }
        let colado = contexto.input(|i| {
            i.events.iter().find_map(|evento| match evento {
                Event::Paste(texto) => Some(texto.clone()),
                _ => None,
            })
        });
        if let Some(texto) = colado {
            self.colar(&texto, pedidos);
        }
        if comando(Key::A) {
            self.selecao.tudo(&self.vista.ids);
        }
        let apagar = contexto.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Delete)
                || i.consume_key(Modifiers::NONE, Key::Backspace)
        });
        if apagar && !self.selecao.ids.is_empty() {
            self.dialogo = Some(Dialogo::Remover);
            return;
        }
        // Com o foco num botão, espaço e setas são dele.
        let foco = contexto.memory(|memoria| memoria.focused());
        let foco_na_lista = foco.is_none_or(|foco| {
            let na_linha = |id: &Id| lista::id_da_linha(*id) == foco;
            self.selecao.cursor.as_ref().is_some_and(na_linha)
                || self.vista.ids.iter().any(na_linha)
        });
        if foco_na_lista {
            self.andar(ui, retrato, pedidos);
        }
    }

    fn andar(&mut self, ui: &Ui, retrato: &Retrato, pedidos: &mut Vec<Pedido>) {
        let contexto = ui.ctx();
        if contexto.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            self.pausar_ou_retomar(retrato, pedidos);
        }
        let Some(ultima) = self.vista.ids.len().checked_sub(1) else {
            return;
        };
        let pagina = ((self.rolagem.altura / ALTURA) as usize)
            .saturating_sub(1)
            .max(1);
        let atual = self
            .selecao
            .cursor
            .and_then(|cursor| self.vista.ids.iter().position(|id| *id == cursor));
        let parado = atual.unwrap_or(0);
        let mut alvo = None;
        let estender = contexto.input_mut(|i| {
            let mut vezes = |tecla| i.count_and_consume_key(Modifiers::NONE, tecla);
            // Sem nada selecionado, a primeira seta seleciona onde o cursor já está.
            let abaixo = vezes(Key::ArrowDown);
            let acima = vezes(Key::ArrowUp);
            if abaixo + acima > 0 {
                alvo = Some(if self.selecao.ids.is_empty() {
                    parado
                } else {
                    (parado + abaixo).saturating_sub(acima)
                });
            }
            for (tecla, destino) in [
                (Key::PageDown, parado + pagina),
                (Key::PageUp, parado.saturating_sub(pagina)),
                (Key::Home, 0),
                (Key::End, ultima),
            ] {
                if vezes(tecla) > 0 {
                    alvo = Some(destino);
                }
            }
            i.modifiers.shift
        });
        let Some(alvo) = alvo.map(|alvo| alvo.min(ultima)) else {
            return;
        };
        let id = self.vista.ids[alvo];
        if estender {
            self.selecao.estender(id, &self.vista.ids);
        } else {
            self.selecao.so(id);
        }
        self.voltar_ao_cursor(contexto);
    }

    /// Linha fora da vista não é desenhada, e o egui tira o foco de quem não foi desenhado.
    fn voltar_ao_cursor(&mut self, contexto: &egui::Context) {
        let cursor = self.selecao.cursor;
        self.rolagem.mostrar = self.vista.ids.iter().position(|id| Some(*id) == cursor);
        contexto.memory_mut(|memoria| {
            // A seta já foi usada aqui: sem isto o egui também moveria o foco por ela.
            memoria.move_focus(Default::default());
            if let Some(cursor) = self.selecao.cursor {
                memoria.request_focus(lista::id_da_linha(cursor));
            } else if let Some(foco) = memoria.focused() {
                memoria.surrender_focus(foco);
            }
        });
    }

    fn colar(&mut self, texto: &str, pedidos: &mut Vec<Pedido>) {
        let antes = pedidos.len();
        pedidos.extend(
            texto
                .lines()
                .map(str::trim)
                .filter(|linha| {
                    linha
                        .get(..8)
                        .is_some_and(|inicio| inicio.eq_ignore_ascii_case("magnet:?"))
                })
                .map(|magnet| Pedido::Previa(Fonte::Magnet(magnet.to_owned()))),
        );
        self.recado = (pedidos.len() == antes)
            .then(|| "O que está copiado não é um magnet. Copie o link e tente de novo.".into());
    }

    fn selecionados<'a>(&'a self, retrato: &'a Retrato) -> impl Iterator<Item = &'a Resumo> {
        // Pela vista, para os pedidos saírem na ordem que a pessoa vê.
        self.vista
            .posicoes
            .iter()
            .filter_map(|posicao| retrato.torrents.get(*posicao))
            .filter(|torrent| self.selecao.ids.contains(&torrent.id))
    }

    fn pausar(&mut self, retrato: &Retrato, pedidos: &mut Vec<Pedido>) {
        self.recado = None;
        pedidos.extend(
            self.selecionados(retrato)
                .filter(|torrent| pode_pausar(torrent.estado))
                .map(|torrent| Pedido::Pausar(torrent.id)),
        );
    }

    fn retomar(&mut self, retrato: &Retrato, pedidos: &mut Vec<Pedido>) {
        self.recado = None;
        pedidos.extend(
            self.selecionados(retrato)
                .filter(|torrent| pode_retomar(torrent))
                .map(|torrent| Pedido::Retomar(torrent.id)),
        );
    }

    /// Espaço: se algum anda, para todos; se nenhum anda, retoma todos.
    fn pausar_ou_retomar(&mut self, retrato: &Retrato, pedidos: &mut Vec<Pedido>) {
        let algum_anda = self
            .selecionados(retrato)
            .any(|torrent| pode_pausar(torrent.estado));
        if algum_anda {
            self.pausar(retrato, pedidos);
        } else {
            self.retomar(retrato, pedidos);
        }
    }

    fn acoes(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        entrada: &Entrada,
        pedidos: &mut Vec<Pedido>,
    ) {
        let retrato = entrada.retrato;
        let mut pausaveis = false;
        let mut retomaveis = false;
        if !self.selecao.ids.is_empty() {
            for torrent in self.selecionados(retrato) {
                pausaveis |= pode_pausar(torrent.estado);
                retomaveis |= pode_retomar(torrent);
            }
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.horizontal(|ui| {
            // Lista vazia já traz os dois botões no meio da tela.
            if !retrato.torrents.is_empty() {
                self.botoes_de_entrada(ui, tokens, pedidos);
                let (divisa, _) = ui.allocate_exact_size(Vec2::new(1.0, ALTURA), Sense::hover());
                ui.painter().vline(
                    divisa.center().x,
                    divisa.y_range().shrink(4.0),
                    (1.0, tokens.borda),
                );
                let discreto = |ui: &mut Ui, ativo, icone, texto| {
                    ui.add_enabled_ui(ativo, |ui| {
                        botao(ui, tokens, Peso::Discreto, icone, texto, false)
                    })
                    .inner
                    .clicked()
                };
                if discreto(ui, retomaveis, icones::RETOMAR, "Retomar") {
                    self.retomar(retrato, pedidos);
                }
                if discreto(ui, pausaveis, icones::PAUSAR, "Pausar") {
                    self.pausar(retrato, pedidos);
                }
                let tem_selecao = !self.selecao.ids.is_empty();
                if discreto(ui, tem_selecao, icones::REMOVER, "Remover") {
                    self.dialogo = Some(Dialogo::Remover);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if botao(ui, tokens, Peso::Discreto, icones::AJUSTES, "Ajustes", true).clicked() {
                    self.dialogo = Some(Dialogo::Ajustes(retrato.config.clone()));
                }
                if !retrato.torrents.is_empty() {
                    let largura = ui.available_width().min(260.0);
                    let filtro = campo(
                        ui,
                        tokens,
                        id_do_filtro(),
                        icones::FILTRAR,
                        "Filtrar por nome",
                        &mut self.filtro,
                        largura,
                    );
                    if filtro.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.filtro.clear();
                        self.atualizar_vista(retrato);
                        self.voltar_ao_cursor(ui.ctx());
                    }
                }
            });
        });
    }

    fn botoes_de_entrada(&mut self, ui: &mut Ui, tokens: &Tokens, pedidos: &mut Vec<Pedido>) {
        let abrir = botao(
            ui,
            tokens,
            Peso::Principal,
            icones::ABRIR,
            "Abrir .torrent",
            false,
        );
        if abrir.clicked() {
            self.recado = None;
            pedidos.push(Pedido::EscolherTorrents);
        }
        let colar = botao(
            ui,
            tokens,
            Peso::Comum,
            icones::MAGNET,
            "Colar magnet",
            false,
        );
        if colar.clicked() {
            // A resposta volta como `Event::Paste`, o mesmo caminho do Cmd/Ctrl+V.
            ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
        }
    }

    fn lateral(&mut self, ui: &mut Ui, tokens: &Tokens, so_icone: bool) {
        ui.ctx().accesskit_node_builder(ui.unique_id(), |no| {
            no.set_role(Role::TabList);
            no.set_label("Estados");
        });
        ui.spacing_mut().item_spacing.y = 2.0;
        for ((texto, estado), quantos) in ABAS.into_iter().zip(self.vista.contas) {
            let marca = estado.map_or((icones::TODOS, tokens.texto_2), |estado| {
                lista::marca_do_estado(estado, tokens)
            });
            let escolhida = self.estado == estado;
            if aba(ui, tokens, marca, texto, quantos, escolhida, so_icone).clicked() {
                self.estado = estado;
            }
        }
    }

    fn centro(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        entrada: &Entrada,
        pedidos: &mut Vec<Pedido>,
    ) {
        if entrada.retrato.torrents.is_empty() {
            self.vazia(ui, tokens, pedidos);
            return;
        }
        // A barra de rolagem ocupa lugar: cabeçalho e linhas usam a mesma largura.
        let largura = ui.available_width() - ui.spacing().scroll.bar_width;
        if let Some(ordem) = lista::cabecalho(ui, tokens, self.ordem, largura) {
            self.ordem = ordem;
        }
        if self.vista.posicoes.is_empty() {
            self.sem_resultado(ui, tokens);
            return;
        }
        self.linhas(ui, tokens, entrada.retrato);
    }

    fn linhas(&mut self, ui: &mut Ui, tokens: &Tokens, retrato: &Retrato) {
        let total = self.vista.posicoes.len();
        let mut rolavel = ScrollArea::vertical()
            .id_salt("lista")
            .auto_shrink(false)
            .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysVisible);
        let altura = ui.available_height();
        if let Some(indice) = self.rolagem.mostrar.take() {
            let topo = indice as f32 * ALTURA;
            let atual = self.rolagem.atual;
            let novo = atual.clamp((topo + ALTURA - altura).max(0.0), topo);
            if novo != atual {
                rolavel = rolavel.vertical_scroll_offset(novo);
            }
        }
        let (ids, posicoes) = (&self.vista.ids, &self.vista.posicoes);
        let (selecao, canais) = (&mut self.selecao, &mut self.canais);
        let reduzir = self.vestida.is_some_and(|(_, reduzir)| reduzir);
        canais.novo_quadro();
        let id_da_lista = ui.unique_id().with("grade");
        let mut voltar_ao_cursor = false;
        let saida = ui
            .scope_builder(UiBuilder::new().scope_id(id_da_lista), |ui| {
                ui.ctx().accesskit_node_builder(ui.unique_id(), |no| {
                    no.set_role(Role::Grid);
                    no.set_label("Torrents");
                    no.set_row_count(total);
                    no.set_multiselectable();
                });
                rolavel.show_rows(ui, ALTURA, total, |ui, visiveis| {
                    // O Tab entra pela linha do cursor ou, se ela não está à vista, pela primeira,
                    // que devolve o foco ao cursor: as teclas agem nele.
                    let primeira = visiveis.start;
                    let cursor = selecao
                        .cursor
                        .and_then(|cursor| {
                            ids[visiveis.clone()].iter().position(|id| *id == cursor)
                        })
                        .map_or(primeira, |posicao| primeira + posicao);
                    for indice in visiveis {
                        let Some(torrent) = retrato.torrents.get(posicoes[indice]) else {
                            continue;
                        };
                        let dados = Linha {
                            torrent,
                            posicao: indice,
                            selecionada: selecao.ids.contains(&torrent.id),
                            focavel: indice == cursor,
                        };
                        let resposta = lista::linha(ui, tokens, canais, &dados, reduzir);
                        if resposta.clicked() {
                            let teclas = ui.input(|i| i.modifiers);
                            if teclas.shift {
                                selecao.estender(torrent.id, ids);
                            } else if teclas.command {
                                selecao.alternar(torrent.id);
                            } else {
                                selecao.so(torrent.id);
                            }
                            resposta.request_focus();
                        } else if resposta.gained_focus() {
                            // Sem direção, foi o leitor de tela que escolheu esta linha.
                            let por_tab = resposta.focused_via() != Some(FocusDirection::None);
                            let alvo = selecao.cursor.filter(|_| por_tab).unwrap_or(torrent.id);
                            if selecao.ids.is_empty() || selecao.cursor != Some(alvo) {
                                selecao.so(alvo);
                            }
                            voltar_ao_cursor = alvo != torrent.id;
                        }
                    }
                })
            })
            .inner;
        self.rolagem.atual = saida.state.clamped_offset().y;
        self.rolagem.altura = saida.inner_rect.height();
        if voltar_ao_cursor {
            self.voltar_ao_cursor(ui.ctx());
            // Sem mostrar nem anunciar o foco na linha de passagem.
            ui.ctx().request_discard("foco de volta ao cursor");
        }
    }

    fn vazia(&mut self, ui: &mut Ui, tokens: &Tokens, pedidos: &mut Vec<Pedido>) {
        meio(ui, 176.0, |ui| {
            canal_seco(ui, tokens);
            ui.add_space(24.0);
            titulo(ui, tokens, "Nenhum torrent na lista");
            ui.add_space(6.0);
            ui.label(
                RichText::new("Abra um arquivo .torrent ou cole um magnet para começar a baixar.")
                    .color(tokens.texto_2),
            );
            ui.add_space(20.0);
            // Centra os dois botões juntos: a largura deles só se conhece depois de desenhar.
            let id = ui.unique_id().with("botoes");
            let largura = ui.data(|dados| dados.get_temp::<f32>(id)).unwrap_or(272.0);
            ui.allocate_ui(Vec2::new(largura, ALTURA), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.botoes_de_entrada(ui, tokens, pedidos);
                    let usada = ui.min_rect().width();
                    if usada != largura {
                        ui.data_mut(|dados| dados.insert_temp(id, usada));
                        ui.ctx().request_discard("largura dos botões");
                    }
                });
            });
        });
    }

    fn sem_resultado(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let aba = ABAS
            .iter()
            .find(|(_, estado)| *estado == self.estado)
            .map_or("Todos", |(texto, _)| texto);
        let filtro = self.filtro.trim().to_owned();
        let explicacao = match (filtro.is_empty(), self.estado) {
            (true, _) => format!("Nenhum torrent está em “{aba}” agora."),
            (false, None) => format!("Nenhum nome contém “{filtro}”."),
            (false, Some(_)) => format!("Nenhum nome em “{aba}” contém “{filtro}”."),
        };
        meio(ui, 112.0, |ui| {
            titulo(ui, tokens, "Nada por aqui");
            ui.add_space(6.0);
            let corte = componentes::texto_cortado(
                ui,
                &explicacao,
                tema::corpo(),
                tokens.texto_2,
                ui.available_width() - 48.0,
            );
            ui.label(corte);
            ui.add_space(20.0);
            let mostrar = botao(
                ui,
                tokens,
                Peso::Comum,
                icones::LIMPAR,
                "Mostrar todos",
                false,
            );
            if mostrar.clicked() {
                self.filtro.clear();
                self.estado = None;
            }
        });
    }

    fn rodape(&mut self, ui: &mut Ui, tokens: &Tokens, entrada: &Entrada) {
        let retrato = entrada.retrato;
        let config = &retrato.config;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut fluxo = |icone, cor, nome: &str, valor: u64, limite: Option<u32>| {
                let limite = limite.map_or_else(
                    || "sem limite".to_owned(),
                    |limite| format!("limite {}", formato::velocidade(limite.into())),
                );
                // Largura fixa: o número muda a cada meio segundo e o resto não pode andar.
                let (area, resposta) =
                    ui.allocate_exact_size(Vec2::new(104.0, ALTURA), Sense::hover());
                let texto = formato::velocidade(valor);
                resposta.widget_info(|| {
                    WidgetInfo::labeled(Role::Status, true, format!("{nome}: {texto}, {limite}"))
                });
                let centro = egui::pos2(area.left() + 8.0, area.center().y);
                componentes::desenhar_icone(ui, centro, icone, cor);
                ui.painter().text(
                    egui::pos2(area.left() + 22.0, area.center().y),
                    egui::Align2::LEFT_CENTER,
                    texto,
                    tema::numero_forte(),
                    tokens.texto,
                );
                ui.label(
                    RichText::new(limite)
                        .font(tema::legenda())
                        .color(tokens.texto_2),
                );
                ui.add_space(18.0);
            };
            fluxo(
                icones::BAIXANDO,
                tokens.turquesa_texto,
                "Descida",
                retrato.descida,
                config.limite_descida,
            );
            fluxo(
                icones::SEMEANDO,
                tokens.semeando,
                "Subida",
                retrato.subida,
                config.limite_subida,
            );
            if config.rede.porta != 0 {
                ui.label(
                    RichText::new(format!("Porta {}", config.rede.porta))
                        .font(tema::legenda())
                        .color(tokens.texto_2),
                );
                ui.add_space(18.0);
            }
            let novo = self.recado.as_deref();
            let recentes: Vec<&str> = novo
                .into_iter()
                .chain(entrada.avisos.iter().rev().map(String::as_str))
                .collect();
            match recentes[..] {
                [] => {
                    let escolhidos = self.selecao.ids.len();
                    if escolhidos > 1 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{escolhidos} selecionados"))
                                    .font(tema::legenda())
                                    .color(tokens.texto),
                            );
                        });
                    }
                }
                [um] => {
                    aviso(ui, tokens, um);
                }
                [ultimo, ref outros @ ..] => {
                    aviso(ui, tokens, &format!("{ultimo} (e mais {})", outros.len()));
                }
            }
        });
    }

    fn dialogos(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        retrato: &Retrato,
        pedidos: &mut Vec<Pedido>,
    ) {
        let Some(mut dialogo) = self.dialogo.take() else {
            return;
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
                ui.set_width(380.0);
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                match &mut dialogo {
                    Dialogo::Remover => self.confirmar_remocao(ui, tokens, retrato, pedidos),
                    Dialogo::Ajustes(config) => ajustes(ui, tokens, config, pedidos),
                }
            });
        if janela.should_close() || janela.inner {
            self.dialogo_fechou = true;
            ui.ctx().request_repaint();
        } else {
            self.dialogo = Some(dialogo);
        }
    }

    /// Devolve se o diálogo terminou.
    fn confirmar_remocao(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        retrato: &Retrato,
        pedidos: &mut Vec<Pedido>,
    ) -> bool {
        let escolhidos: Vec<&Resumo> = self.selecionados(retrato).collect();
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
            let largura = ui.available_width();
            let nome = componentes::texto_cortado(
                ui,
                &primeiro.nome,
                tema::enfase(),
                tokens.texto,
                largura,
            );
            ui.label(nome);
            ui.add_space(6.0);
        }
        let sai = if escolhidos.len() == 1 {
            "Ele sai"
        } else {
            "Eles saem"
        };
        let explicacao = format!("{sai} da lista. Os arquivos já baixados ficam na pasta.");
        ui.label(RichText::new(explicacao).color(tokens.texto_2));
        ui.add_space(24.0);
        let ids: Vec<Id> = escolhidos.iter().map(|torrent| torrent.id).collect();
        let (remover, cancelar) = rodape_do_dialogo(ui, tokens, icones::REMOVER, "Remover");
        if remover {
            self.recado = None;
            pedidos.extend(ids.into_iter().map(|id| Pedido::Remover(id, false)));
        }
        remover || cancelar
    }
}

/// Devolve se o diálogo terminou.
fn ajustes(ui: &mut Ui, tokens: &Tokens, config: &mut Config, pedidos: &mut Vec<Pedido>) -> bool {
    titulo_do_dialogo(ui, tokens, "Ajustes");
    ui.add_space(16.0);
    let mut claro = config.tema == Tema::Claro;
    let mut mudou = caixa(ui, tokens, &mut claro, "Tema claro").changed();
    config.tema = if claro { Tema::Claro } else { Tema::Escuro };
    ui.add_space(4.0);
    mudou |= caixa(
        ui,
        tokens,
        &mut config.reduzir_movimento,
        "Reduzir movimento",
    )
    .changed();
    if mudou {
        pedidos.push(Pedido::Configurar(config.clone()));
    }
    ui.add_space(24.0);
    let mut fechou = false;
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let fechar = botao(ui, tokens, Peso::Comum, icones::LIMPAR, "Fechar", false);
        focar_ao_abrir(ui, &fechar);
        fechou = fechar.clicked();
    });
    fechou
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
    titulo(ui, tokens, texto);
}

/// Devolve se a pessoa confirmou e se cancelou.
fn rodape_do_dialogo(ui: &mut Ui, tokens: &Tokens, icone: char, confirmar: &str) -> (bool, bool) {
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let sim = botao(ui, tokens, Peso::Principal, icone, confirmar, false);
        let nao = botao(ui, tokens, Peso::Comum, icones::LIMPAR, "Cancelar", false);
        focar_ao_abrir(ui, &nao);
        (sim.clicked(), nao.clicked())
    })
    .inner
}

/// Põe o teclado dentro do diálogo. Enter sem querer não pode confirmar nada.
fn focar_ao_abrir(ui: &Ui, resposta: &egui::Response) {
    let foco = ui.memory(|memoria| memoria.focused());
    let dentro = foco
        .and_then(|foco| ui.ctx().read_response(foco))
        .is_some_and(|resposta| resposta.layer_id == ui.layer_id());
    if !dentro {
        resposta.request_focus();
    }
}

fn titulo(ui: &mut Ui, tokens: &Tokens, texto: &str) {
    ui.label(
        RichText::new(texto)
            .font(tema::titulo())
            .color(tokens.texto),
    );
}

/// Coluna centrada na área que sobra. `altura` é a do conteúdo.
fn meio(ui: &mut Ui, altura: f32, conteudo: impl FnOnce(&mut Ui)) {
    // Um pouco acima do centro exato, que aos olhos parece baixo.
    let sobra = (ui.available_height() - altura).max(0.0) * 0.45;
    ui.add_space(sobra);
    ui.vertical_centered(conteudo);
}

/// O canal antes da primeira água. Enfeite: não entra na árvore de acessibilidade.
fn canal_seco(ui: &mut Ui, tokens: &Tokens) {
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(canal::CELULAS as f32 * 7.0 + 2.0, 32.0),
        Sense::hover(),
    );
    canal::desenhar_seco(ui.painter(), area, tokens);
}
