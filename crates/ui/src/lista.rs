//! Lista de torrents: colunas, ordem, seleção e desenho da linha.

use std::{
    cmp::{Ordering, Reverse},
    collections::HashSet,
    time::Duration,
};

use egui::{
    Color32, Rect, Response, Sense, Ui, Vec2, WidgetInfo,
    accesskit::{Role, SortDirection},
    pos2,
};
use seedpace_core::{Id, State, Summary, formato};

use crate::{
    canal::{CELULAS, Canais, celulas},
    componentes, icones,
    tema::{self, ALTURA, Tokens},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coluna {
    Nome,
    State,
    Pedacos,
    Descida,
    Subida,
    Resta,
    Ratio,
    Tamanho,
}

const COLUNAS: [Coluna; 8] = [
    Coluna::Nome,
    Coluna::State,
    Coluna::Pedacos,
    Coluna::Descida,
    Coluna::Subida,
    Coluna::Resta,
    Coluna::Ratio,
    Coluna::Tamanho,
];

impl Coluna {
    fn titulo(self) -> &'static str {
        match self {
            Self::Nome => "Nome",
            Self::State => "Estado",
            Self::Pedacos => "Pedaços",
            Self::Descida => "Descida",
            Self::Subida => "Subida",
            Self::Resta => "Resta",
            Self::Ratio => "Ratio",
            Self::Tamanho => "Tamanho",
        }
    }

    /// Número alinha à direita para as casas ficarem uma embaixo da outra.
    fn e_numero(self) -> bool {
        !matches!(self, Self::Nome | Self::State | Self::Pedacos)
    }
}

/// Coluna e se é decrescente. Sem ordem escolhida, vale a da fila.
pub type Ordem = Option<(Coluna, bool)>;

const LARGURA_DO_NUMERO: f32 = 38.0;

/// Na janela mínima o estado longo é abreviado, para o nome do torrent caber.
fn apertada(area: Rect) -> bool {
    area.width() < 950.0
}

/// Onde cada coluna começa e termina. O nome fica com o que sobra.
fn trilhos(area: Rect) -> [Rect; 8] {
    let largura = area.width();
    // Largura do canal em múltiplo das células, para cada uma cair em pontos inteiros.
    let (espaco, state, pontos_por_celula) = match largura {
        _ if apertada(area) => (10.0, 98.0, 2.0),
        ..1250.0 => (16.0, 146.0, 3.0),
        _ => (24.0, 146.0, 4.0),
    };
    let canal = CELULAS as f32 * pontos_por_celula + 2.0;
    let fixas = [
        0.0,
        state,
        canal + LARGURA_DO_NUMERO,
        88.0,
        88.0,
        82.0,
        46.0,
        74.0,
    ];
    let margem = 12.0;
    let ocupado = fixas.iter().sum::<f32>() + espaco * 7.0 + margem * 2.0;
    let mut x = area.left() + margem;
    let mut trilhos = [area; 8];
    for (trilho, fixa) in trilhos.iter_mut().zip(fixas) {
        let largura = if fixa == 0.0 {
            (largura - ocupado).max(0.0)
        } else {
            fixa
        };
        *trilho = Rect::from_min_size(pos2(x, area.top()), Vec2::new(largura, area.height()));
        x += largura + espaco;
    }
    trilhos
}

/// Desenha o cabeçalho e devolve a ordem depois do clique, se houve.
pub fn cabecalho(ui: &mut Ui, tokens: &Tokens, ordem: Ordem, largura: f32) -> Option<Ordem> {
    let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ALTURA), Sense::hover());
    ui.painter().rect_filled(area, 0.0, tokens.superficie_2);
    let area_das_linhas = Rect::from_min_size(area.min, Vec2::new(largura, ALTURA));
    let mut new = None;
    for (coluna, trilho) in COLUNAS.into_iter().zip(trilhos(area_das_linhas)) {
        let resposta = ui.interact(
            trilho.expand2(Vec2::new(6.0, 0.0)),
            ui.scope_id().with(coluna.titulo()),
            Sense::click(),
        );
        let direcao = ordem.filter(|(atual, _)| *atual == coluna);
        resposta.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, coluna.titulo()));
        ui.ctx().accesskit_node_builder(resposta.id, |no| {
            if let Some((_, decrescente)) = direcao {
                no.set_sort_direction(if decrescente {
                    SortDirection::Descending
                } else {
                    SortDirection::Ascending
                });
            }
        });
        let cor = if direcao.is_some() || resposta.hovered() {
            tokens.texto
        } else {
            tokens.texto_2
        };
        let texto = ui
            .painter()
            .layout_no_wrap(coluna.titulo().to_owned(), tema::legenda(), cor);
        let (x, x_da_seta) = if coluna.e_numero() {
            let x = trilho.right() - texto.size().x;
            (x, x - 9.0)
        } else {
            (trilho.left(), trilho.left() + texto.size().x + 10.0)
        };
        componentes::texto_centrado(ui, x, area, texto, cor);
        if let Some((_, decrescente)) = direcao {
            let seta = if decrescente {
                icones::DECRESCENTE
            } else {
                icones::CRESCENTE
            };
            let centro = pos2(x_da_seta, area.center().y);
            ui.painter().text(
                centro,
                egui::Align2::CENTER_CENTER,
                seta,
                tema::icone(10.0),
                tokens.turquesa_texto,
            );
        }
        componentes::foco(ui, tokens, &resposta);
        if resposta.clicked() {
            // Terceiro clique volta para a ordem da fila.
            new = Some(match direcao {
                None => Some((coluna, false)),
                Some((_, false)) => Some((coluna, true)),
                Some((_, true)) => None,
            });
        }
        resposta.on_hover_text(match direcao {
            None => "Ordenar crescente",
            Some((_, false)) => "Ordenar decrescente",
            Some((_, true)) => "Voltar à ordem da fila",
        });
    }
    ui.painter()
        .hline(area.x_range(), area.bottom() - 0.5, (1.0, tokens.borda));
    new
}

/// Posições de `torrents` que passam no filtro, já na ordem pedida.
pub fn vista(torrents: &[Summary], filtro: &str, state: Option<State>, ordem: Ordem) -> Vec<usize> {
    let filtro = filtro.trim().to_lowercase();
    let mut vista: Vec<usize> = (0..torrents.len())
        .filter(|posicao| {
            let torrent = &torrents[*posicao];
            state.is_none_or(|state| torrent.state == state)
                && (filtro.is_empty() || torrent.name.to_lowercase().contains(&filtro))
        })
        .collect();
    vista.sort_by_key(|posicao| torrents[*posicao].position);
    let Some((coluna, decrescente)) = ordem else {
        return vista;
    };
    if coluna == Coluna::Nome {
        let name = |posicao: &usize| torrents[*posicao].name.to_lowercase();
        if decrescente {
            vista.sort_by_cached_key(|posicao| Reverse(name(posicao)));
        } else {
            vista.sort_by_cached_key(name);
        }
        return vista;
    }
    vista.sort_by(|um, outro| {
        let comparado = comparar(&torrents[*um], &torrents[*outro], coluna);
        if decrescente {
            comparado.reverse()
        } else {
            comparado
        }
    });
    vista
}

fn comparar(um: &Summary, outro: &Summary, coluna: Coluna) -> Ordering {
    let ratio = |torrent: &Summary| torrent.uploaded as f64 / torrent.size.max(1) as f64;
    match coluna {
        Coluna::Nome => um.name.cmp(&outro.name),
        Coluna::State => (um.state as u8).cmp(&(outro.state as u8)),
        Coluna::Pedacos => um.progress().total_cmp(&outro.progress()),
        Coluna::Descida => um.down_rate.cmp(&outro.down_rate),
        Coluna::Subida => um.up_rate.cmp(&outro.up_rate),
        Coluna::Resta => um
            .eta
            .unwrap_or(Duration::MAX)
            .cmp(&outro.eta.unwrap_or(Duration::MAX)),
        Coluna::Ratio => ratio(um).total_cmp(&ratio(outro)),
        Coluna::Tamanho => um.size.cmp(&outro.size),
    }
}

/// Torrents selecionados, onde o teclado está e de onde o Shift estende.
#[derive(Debug, Default)]
pub struct Selecao {
    pub ids: HashSet<Id>,
    pub cursor: Option<Id>,
    ancora: Option<Id>,
}

impl Selecao {
    pub fn so(&mut self, id: Id) {
        self.ids = HashSet::from([id]);
        (self.cursor, self.ancora) = (Some(id), Some(id));
    }

    pub fn alternar(&mut self, id: Id) {
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
        (self.cursor, self.ancora) = (Some(id), Some(id));
    }

    /// Da âncora até `id`, na ordem mostrada.
    pub fn estender(&mut self, id: Id, mostrados: &[Id]) {
        let onde = |alvo: Id| mostrados.iter().position(|mostrado| *mostrado == alvo);
        let Some((inicio, fim)) = self.ancora.and_then(onde).zip(onde(id)) else {
            self.so(id);
            return;
        };
        self.ids = mostrados[inicio.min(fim)..=inicio.max(fim)]
            .iter()
            .copied()
            .collect();
        self.cursor = Some(id);
    }

    pub fn tudo(&mut self, mostrados: &[Id]) {
        self.ids = mostrados.iter().copied().collect();
        self.cursor = self.cursor.or(mostrados.first().copied());
        self.ancora = self.ancora.or(self.cursor);
    }

    /// Solta quem saiu da vista: remover nunca atinge o que o filtro esconde.
    /// O cursor passa para quem ficou no lugar dele, sem selecionar: a pessoa não pediu.
    pub fn conferir(&mut self, antes: &[Id], mostrados: &[Id]) {
        let presentes: HashSet<Id> = mostrados.iter().copied().collect();
        self.ids.retain(|id| presentes.contains(id));
        self.ancora = self.ancora.filter(|id| presentes.contains(id));
        let Some(cursor) = self.cursor.filter(|id| !presentes.contains(id)) else {
            return;
        };
        let lugar = antes.iter().position(|id| *id == cursor).unwrap_or(0);
        self.cursor = mostrados
            .get(lugar.min(mostrados.len().saturating_sub(1)))
            .copied();
    }
}

/// Baixando com zero pares não é o mesmo que baixar: a pessoa precisa ver que está preso.
pub fn sem_pares(torrent: &Summary) -> bool {
    torrent.state == State::Downloading && torrent.peers == 0
}

pub fn estado_mostrado(torrent: &Summary) -> String {
    if sem_pares(torrent) {
        return "sem pares".to_owned();
    }
    if torrent.awaiting_choice {
        return "aguardando escolha".to_owned();
    }
    torrent.state.to_string()
}

pub fn marca_do_estado(state: State, tokens: &Tokens) -> (char, Color32) {
    match state {
        State::FetchingMetadata => (icones::BUSCANDO, tokens.texto_2),
        State::Verifying => (icones::VERIFICANDO, tokens.verificando),
        State::Downloading => (icones::BAIXANDO, tokens.turquesa_texto),
        State::Seeding => (icones::SEMEANDO, tokens.semeando),
        State::Queued => (icones::NA_FILA, tokens.texto_2),
        State::Stopped => (icones::PARADO, tokens.texto_2),
        State::Completed => (icones::CONCLUIDO, tokens.turquesa_texto),
        State::Failed => (icones::ALERTA, tokens.error),
    }
}

/// O que o leitor de tela diz da linha: só o que faz sentido naquele estado.
fn nome_acessivel(torrent: &Summary) -> String {
    let mut partes = vec![torrent.name.clone(), torrent.state.to_string()];
    if sem_pares(torrent) || torrent.awaiting_choice {
        partes.push(estado_mostrado(torrent));
    }
    if torrent.state != State::FetchingMetadata {
        partes.push(formato::porcentagem(torrent.downloaded, torrent.size));
    }
    match torrent.state {
        State::Downloading => {
            partes.push(formato::velocidade(torrent.down_rate));
            if torrent.eta.is_some() {
                partes.push(format!("restam {}", formato::tempo_restante(torrent.eta)));
            }
        }
        State::Seeding => {
            partes.push(format!("enviando {}", formato::velocidade(torrent.up_rate)));
        }
        _ => {}
    }
    partes.extend(torrent.error.clone());
    partes.join(", ")
}

pub struct Linha<'a> {
    pub torrent: &'a Summary,
    pub posicao: usize,
    pub selecionada: bool,
    /// Uma linha só recebe Tab; as setas andam nas outras.
    pub focavel: bool,
}

pub fn id_da_linha(id: Id) -> egui::Id {
    egui::Id::unique(("linha", id))
}

pub fn linha(
    ui: &mut Ui,
    tokens: &Tokens,
    canais: &mut Canais,
    dados: &Linha,
    reduce_motion: bool,
) -> Response {
    let torrent = dados.torrent;
    let (_, area) = ui.allocate_space(Vec2::new(ui.available_width(), ALTURA));
    let sentido = if dados.focavel {
        Sense::click()
    } else {
        Sense::CLICK
    };
    let resposta = ui.interact(area, id_da_linha(torrent.id), sentido);
    resposta.widget_info(|| WidgetInfo::labeled(Role::Row, true, nome_acessivel(torrent)));
    ui.ctx().accesskit_node_builder(resposta.id, |no| {
        no.set_selected(dados.selecionada);
        no.set_row_index(dados.posicao);
        no.set_description(format!(
            "{}, ratio {}",
            formato::bytes(torrent.size),
            formato::ratio(torrent.uploaded, torrent.size)
        ));
    });

    if dados.selecionada {
        ui.painter().rect_filled(area, 0.0, tokens.superficie_2);
        let marca = Rect::from_min_size(area.min, Vec2::new(3.0, ALTURA));
        ui.painter().rect_filled(marca, 0.0, tokens.turquesa);
    } else if resposta.hovered() {
        let fundo = tokens.superficie.lerp_to_gamma(tokens.superficie_2, 0.6);
        ui.painter().rect_filled(area, 0.0, fundo);
    }
    let [name, state, pieces, down_rate, up_rate, eta, ratio, size] = trilhos(area);

    let texto =
        componentes::texto_cortado(ui, &torrent.name, tema::corpo(), tokens.texto, name.width());
    let cortado = texto.job.text != torrent.name;
    componentes::texto_centrado(ui, name.left(), name, texto, tokens.texto);

    let (icone, cor) = if sem_pares(torrent) {
        (icones::SEM_PARES, tokens.verificando)
    } else {
        marca_do_estado(torrent.state, tokens)
    };
    componentes::desenhar_icone(ui, pos2(state.left() + 8.0, state.center().y), icone, cor);
    let cor_do_texto = match torrent.state {
        State::Failed => tokens.error,
        _ if sem_pares(torrent) => tokens.verificando,
        State::Downloading | State::Seeding | State::Verifying => tokens.texto,
        _ => tokens.texto_2,
    };
    let mostrado = match estado_mostrado(torrent) {
        longo if !apertada(area) => longo,
        _ if torrent.awaiting_choice => "aguardando".to_owned(),
        _ if torrent.state == State::FetchingMetadata => "metadados".to_owned(),
        curto => curto,
    };
    let texto = ui
        .painter()
        .layout_no_wrap(mostrado, tema::corpo(), cor_do_texto);
    componentes::texto_centrado(ui, state.left() + 22.0, state, texto, cor_do_texto);

    let canal = Rect::from_min_max(
        pos2(pieces.left(), pieces.center().y - 7.0),
        pos2(pieces.right() - LARGURA_DO_NUMERO, pieces.center().y + 7.0),
    );
    let agua = celulas(torrent);
    canais.desenhar(ui.painter(), canal, torrent, &agua, tokens, reduce_motion);

    let conhecido = torrent.state != State::FetchingMetadata;
    let numero = |trilho: Rect, texto: Option<String>| {
        let cor = if texto.is_some() {
            tokens.texto
        } else {
            tokens.texto_2
        };
        ui.painter().text(
            pos2(trilho.right(), trilho.center().y),
            egui::Align2::RIGHT_CENTER,
            texto.unwrap_or_else(|| "–".to_owned()),
            tema::numero(),
            cor,
        );
    };
    let velocidade = |valor: u64| (valor > 0).then(|| formato::velocidade(valor));
    numero(
        pieces,
        conhecido.then(|| formato::porcentagem(torrent.downloaded, torrent.size)),
    );
    numero(down_rate, velocidade(torrent.down_rate));
    numero(up_rate, velocidade(torrent.up_rate));
    numero(
        eta,
        (torrent.state == State::Downloading).then(|| formato::tempo_restante(torrent.eta)),
    );
    numero(
        ratio,
        conhecido.then(|| formato::ratio(torrent.uploaded, torrent.size)),
    );
    numero(size, conhecido.then(|| formato::bytes(torrent.size)));

    componentes::foco(ui, tokens, &resposta);
    match (&torrent.error, cortado) {
        (Some(error), _) => resposta.on_hover_text(format!("{}\n{error}", torrent.name)),
        (None, true) => resposta.on_hover_text(&torrent.name),
        (None, false) => resposta,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn torrent(numero: u8, name: &str, state: State, size: u64) -> Summary {
        Summary {
            id: Id([numero; 20]),
            name: name.into(),
            dir: PathBuf::new(),
            state,
            error: None,
            awaiting_choice: false,
            size,
            downloaded: 0,
            uploaded: 0,
            down_rate: 0,
            up_rate: 0,
            eta: None,
            peers: 0,
            position: u32::from(10 - numero),
            piece_bar: vec![],
            added_at: 0,
            completed_at: None,
        }
    }

    fn exemplos() -> Vec<Summary> {
        vec![
            torrent(1, "Serra", State::Downloading, 300),
            torrent(2, "disco", State::Stopped, 100),
            torrent(3, "Água", State::Stopped, 200),
        ]
    }

    #[test]
    fn vista_filtra_e_ordena_e_sem_ordem_segue_a_fila() {
        let torrents = exemplos();
        assert_eq!(vista(&torrents, "", None, None), [2, 1, 0]);
        assert_eq!(vista(&torrents, " SER ", None, None), [0]);
        assert_eq!(vista(&torrents, "", Some(State::Stopped), None), [2, 1]);
        let por_nome = Some((Coluna::Nome, false));
        assert_eq!(vista(&torrents, "", None, por_nome), [1, 0, 2]);
        let maior_primeiro = Some((Coluna::Tamanho, true));
        assert_eq!(vista(&torrents, "", None, maior_primeiro), [0, 2, 1]);
    }

    #[test]
    fn selecao_estende_da_ancora_e_solta_quem_o_filtro_escondeu() {
        let ids: Vec<Id> = (0..5).map(|numero| Id([numero; 20])).collect();
        let mut selecao = Selecao::default();
        selecao.so(ids[2]);
        selecao.estender(ids[4], &ids);
        assert_eq!(selecao.ids.len(), 3);
        selecao.estender(ids[1], &ids);
        assert_eq!(selecao.ids, HashSet::from([ids[1], ids[2]]));

        selecao.conferir(&ids, &[ids[0], ids[2], ids[3]]);
        assert_eq!(selecao.ids, HashSet::from([ids[2]]));
        assert_eq!(selecao.cursor, Some(ids[2]));

        selecao.conferir(&ids, &[]);
        assert!(selecao.ids.is_empty() && selecao.cursor.is_none());
    }

    #[test]
    fn quem_sai_leva_o_cursor_para_o_vizinho_sem_selecionar() {
        let ids: Vec<Id> = (0..3).map(|numero| Id([numero; 20])).collect();
        let mut selecao = Selecao::default();
        selecao.so(ids[1]);
        selecao.conferir(&ids, &[ids[0], ids[2]]);
        assert_eq!(selecao.cursor, Some(ids[2]));
        assert!(selecao.ids.is_empty());
    }

    #[test]
    fn zero_pares_so_aparece_em_quem_esta_baixando() {
        let mostrados: Vec<String> = exemplos().iter().map(estado_mostrado).collect();
        assert_eq!(mostrados, ["sem pares", "parado", "parado"]);
    }
}
