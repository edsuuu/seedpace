//! Lista de torrents: colunas, ordem, seleção e desenho da linha.

use std::{
    cmp::{Ordering, Reverse},
    collections::HashSet,
    time::Duration,
};

use correnteza_nucleo::{Estado, Id, Resumo, formato};
use egui::{
    Color32, Rect, Response, Sense, Ui, Vec2, WidgetInfo,
    accesskit::{Role, SortDirection},
    pos2,
};

use crate::{
    canal::{CELULAS, Canais, celulas},
    componentes, icones,
    tema::{self, ALTURA, Tokens},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coluna {
    Nome,
    Estado,
    Pedacos,
    Descida,
    Subida,
    Resta,
    Ratio,
    Tamanho,
}

const COLUNAS: [Coluna; 8] = [
    Coluna::Nome,
    Coluna::Estado,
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
            Self::Estado => "Estado",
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
        !matches!(self, Self::Nome | Self::Estado | Self::Pedacos)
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
    let (espaco, estado, pontos_por_celula) = match largura {
        _ if apertada(area) => (10.0, 98.0, 2.0),
        ..1250.0 => (16.0, 146.0, 3.0),
        _ => (24.0, 146.0, 4.0),
    };
    let canal = CELULAS as f32 * pontos_por_celula + 2.0;
    let fixas = [
        0.0,
        estado,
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
    let mut nova = None;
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
            nova = Some(match direcao {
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
    nova
}

/// Posições de `torrents` que passam no filtro, já na ordem pedida.
pub fn vista(
    torrents: &[Resumo],
    filtro: &str,
    estado: Option<Estado>,
    ordem: Ordem,
) -> Vec<usize> {
    let filtro = filtro.trim().to_lowercase();
    let mut vista: Vec<usize> = (0..torrents.len())
        .filter(|posicao| {
            let torrent = &torrents[*posicao];
            estado.is_none_or(|estado| torrent.estado == estado)
                && (filtro.is_empty() || torrent.nome.to_lowercase().contains(&filtro))
        })
        .collect();
    vista.sort_by_key(|posicao| torrents[*posicao].ordem);
    let Some((coluna, decrescente)) = ordem else {
        return vista;
    };
    if coluna == Coluna::Nome {
        let nome = |posicao: &usize| torrents[*posicao].nome.to_lowercase();
        if decrescente {
            vista.sort_by_cached_key(|posicao| Reverse(nome(posicao)));
        } else {
            vista.sort_by_cached_key(nome);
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

fn comparar(um: &Resumo, outro: &Resumo, coluna: Coluna) -> Ordering {
    let ratio = |torrent: &Resumo| torrent.enviado as f64 / torrent.tamanho.max(1) as f64;
    match coluna {
        Coluna::Nome => um.nome.cmp(&outro.nome),
        Coluna::Estado => (um.estado as u8).cmp(&(outro.estado as u8)),
        Coluna::Pedacos => um.progresso().total_cmp(&outro.progresso()),
        Coluna::Descida => um.descida.cmp(&outro.descida),
        Coluna::Subida => um.subida.cmp(&outro.subida),
        Coluna::Resta => um
            .resta
            .unwrap_or(Duration::MAX)
            .cmp(&outro.resta.unwrap_or(Duration::MAX)),
        Coluna::Ratio => ratio(um).total_cmp(&ratio(outro)),
        Coluna::Tamanho => um.tamanho.cmp(&outro.tamanho),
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
pub fn sem_pares(torrent: &Resumo) -> bool {
    torrent.estado == Estado::Baixando && torrent.pares == 0
}

pub fn estado_mostrado(torrent: &Resumo) -> String {
    if sem_pares(torrent) {
        return "sem pares".to_owned();
    }
    if torrent.aguarda_escolha {
        return "aguardando escolha".to_owned();
    }
    torrent.estado.to_string()
}

pub fn marca_do_estado(estado: Estado, tokens: &Tokens) -> (char, Color32) {
    match estado {
        Estado::BuscandoMetadados => (icones::BUSCANDO, tokens.texto_2),
        Estado::Verificando => (icones::VERIFICANDO, tokens.verificando),
        Estado::Baixando => (icones::BAIXANDO, tokens.turquesa_texto),
        Estado::Semeando => (icones::SEMEANDO, tokens.semeando),
        Estado::NaFila => (icones::NA_FILA, tokens.texto_2),
        Estado::Parado => (icones::PARADO, tokens.texto_2),
        Estado::Concluido => (icones::CONCLUIDO, tokens.turquesa_texto),
        Estado::ComErro => (icones::ALERTA, tokens.erro),
    }
}

/// O que o leitor de tela diz da linha: só o que faz sentido naquele estado.
fn nome_acessivel(torrent: &Resumo) -> String {
    let mut partes = vec![torrent.nome.clone(), torrent.estado.to_string()];
    if sem_pares(torrent) || torrent.aguarda_escolha {
        partes.push(estado_mostrado(torrent));
    }
    if torrent.estado != Estado::BuscandoMetadados {
        partes.push(formato::porcentagem(torrent.baixado, torrent.tamanho));
    }
    match torrent.estado {
        Estado::Baixando => {
            partes.push(formato::velocidade(torrent.descida));
            if torrent.resta.is_some() {
                partes.push(format!("restam {}", formato::tempo_restante(torrent.resta)));
            }
        }
        Estado::Semeando => {
            partes.push(format!("enviando {}", formato::velocidade(torrent.subida)));
        }
        _ => {}
    }
    partes.extend(torrent.erro.clone());
    partes.join(", ")
}

pub struct Linha<'a> {
    pub torrent: &'a Resumo,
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
    reduzir_movimento: bool,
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
            formato::bytes(torrent.tamanho),
            formato::ratio(torrent.enviado, torrent.tamanho)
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
    let [
        nome,
        estado,
        pedacos,
        descida,
        subida,
        resta,
        ratio,
        tamanho,
    ] = trilhos(area);

    let texto =
        componentes::texto_cortado(ui, &torrent.nome, tema::corpo(), tokens.texto, nome.width());
    let cortado = texto.job.text != torrent.nome;
    componentes::texto_centrado(ui, nome.left(), nome, texto, tokens.texto);

    let (icone, cor) = if sem_pares(torrent) {
        (icones::SEM_PARES, tokens.verificando)
    } else {
        marca_do_estado(torrent.estado, tokens)
    };
    componentes::desenhar_icone(ui, pos2(estado.left() + 8.0, estado.center().y), icone, cor);
    let cor_do_texto = match torrent.estado {
        Estado::ComErro => tokens.erro,
        _ if sem_pares(torrent) => tokens.verificando,
        Estado::Baixando | Estado::Semeando | Estado::Verificando => tokens.texto,
        _ => tokens.texto_2,
    };
    let mostrado = match estado_mostrado(torrent) {
        longo if !apertada(area) => longo,
        _ if torrent.aguarda_escolha => "aguardando".to_owned(),
        _ if torrent.estado == Estado::BuscandoMetadados => "metadados".to_owned(),
        curto => curto,
    };
    let texto = ui
        .painter()
        .layout_no_wrap(mostrado, tema::corpo(), cor_do_texto);
    componentes::texto_centrado(ui, estado.left() + 22.0, estado, texto, cor_do_texto);

    let canal = Rect::from_min_max(
        pos2(pedacos.left(), pedacos.center().y - 7.0),
        pos2(
            pedacos.right() - LARGURA_DO_NUMERO,
            pedacos.center().y + 7.0,
        ),
    );
    let agua = celulas(torrent);
    canais.desenhar(
        ui.painter(),
        canal,
        torrent,
        &agua,
        tokens,
        reduzir_movimento,
    );

    let conhecido = torrent.estado != Estado::BuscandoMetadados;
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
        pedacos,
        conhecido.then(|| formato::porcentagem(torrent.baixado, torrent.tamanho)),
    );
    numero(descida, velocidade(torrent.descida));
    numero(subida, velocidade(torrent.subida));
    numero(
        resta,
        (torrent.estado == Estado::Baixando).then(|| formato::tempo_restante(torrent.resta)),
    );
    numero(
        ratio,
        conhecido.then(|| formato::ratio(torrent.enviado, torrent.tamanho)),
    );
    numero(tamanho, conhecido.then(|| formato::bytes(torrent.tamanho)));

    componentes::foco(ui, tokens, &resposta);
    match (&torrent.erro, cortado) {
        (Some(erro), _) => resposta.on_hover_text(format!("{}\n{erro}", torrent.nome)),
        (None, true) => resposta.on_hover_text(&torrent.nome),
        (None, false) => resposta,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn torrent(numero: u8, nome: &str, estado: Estado, tamanho: u64) -> Resumo {
        Resumo {
            id: Id([numero; 20]),
            nome: nome.into(),
            pasta: PathBuf::new(),
            estado,
            erro: None,
            aguarda_escolha: false,
            tamanho,
            baixado: 0,
            enviado: 0,
            descida: 0,
            subida: 0,
            resta: None,
            pares: 0,
            ordem: u32::from(10 - numero),
            canal: vec![],
            adicionado_em: 0,
            concluido_em: None,
        }
    }

    fn exemplos() -> Vec<Resumo> {
        vec![
            torrent(1, "Serra", Estado::Baixando, 300),
            torrent(2, "disco", Estado::Parado, 100),
            torrent(3, "Água", Estado::Parado, 200),
        ]
    }

    #[test]
    fn vista_filtra_e_ordena_e_sem_ordem_segue_a_fila() {
        let torrents = exemplos();
        assert_eq!(vista(&torrents, "", None, None), [2, 1, 0]);
        assert_eq!(vista(&torrents, " SER ", None, None), [0]);
        assert_eq!(vista(&torrents, "", Some(Estado::Parado), None), [2, 1]);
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
