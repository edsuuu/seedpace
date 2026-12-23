//! Interface do Correnteza: função do [`Retrato`] que devolve [`Pedido`]s.

use std::path::PathBuf;

use correnteza_nucleo::{
    Adicao, Config, Detalhe, Erro, Fonte, Id, Previa, Resumo, Retrato, formato,
};
use egui::{
    Align2, Color32, CornerRadius, FontId, Rect, Sense, Ui, Vec2, WidgetInfo,
    accesskit::Role,
    pos2,
    text::{LayoutJob, TextWrapping},
};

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
pub struct Tela {}

const ALTURA_DA_LINHA: f32 = 28.0;
const FUNDO: Color32 = Color32::from_rgb(0x0f, 0x13, 0x17);
const CANAL: Color32 = Color32::from_rgb(0x2a, 0x33, 0x3c);
const TEXTO: Color32 = Color32::from_rgb(0xe6, 0xed, 0xf0);
const TEXTO_2: Color32 = Color32::from_rgb(0x9a, 0xa7, 0xb0);
const TURQUESA: Color32 = Color32::from_rgb(0x2d, 0xd4, 0xbf);
const ERRO: Color32 = Color32::from_rgb(0xff, 0x8a, 0x80);

impl Tela {
    pub fn desenhar(&mut self, ui: &mut Ui, entrada: &Entrada) -> Vec<Pedido> {
        egui::Frame::new()
            .fill(FUNDO)
            .inner_margin(12)
            .show(ui, |ui| {
                for aviso in entrada.avisos {
                    ui.colored_label(ERRO, aviso);
                }
                let torrents = &entrada.retrato.torrents;
                if torrents.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.colored_label(TEXTO_2, "Nenhum torrent na lista")
                    });
                    return;
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical().auto_shrink(false).show_rows(
                    ui,
                    ALTURA_DA_LINHA,
                    torrents.len(),
                    |ui, visiveis| {
                        torrents[visiveis]
                            .iter()
                            .for_each(|torrent| linha(ui, torrent))
                    },
                );
            });
        Vec::new()
    }
}

fn linha(ui: &mut Ui, torrent: &Resumo) {
    let feito = formato::porcentagem(torrent.baixado, torrent.tamanho);
    let descida = formato::velocidade(torrent.descida);
    let resta = formato::tempo_restante(torrent.resta);
    let (area, resposta) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ALTURA_DA_LINHA),
        Sense::hover(),
    );
    resposta.widget_info(|| {
        let nome = format!(
            "{}, {}, {feito}, {descida}, restam {resta}",
            torrent.nome, torrent.estado
        );
        WidgetInfo::labeled(Role::Row, true, nome)
    });

    let em = |fracao: f32| area.left() + area.width() * fracao;
    let escrever = |x: f32, texto: &str, cor| {
        ui.painter().text(
            pos2(x, area.center().y),
            Align2::LEFT_CENTER,
            texto,
            FontId::proportional(13.0),
            cor,
        );
    };

    let mut nome =
        LayoutJob::simple_singleline(torrent.nome.clone(), FontId::proportional(13.0), TEXTO);
    nome.wrap = TextWrapping::truncate_at_width(em(0.40) - em(0.0));
    let nome = ui.fonts_mut(|fontes| fontes.layout_job(nome));
    ui.painter().galley(
        pos2(em(0.0), area.center().y - nome.size().y / 2.0),
        nome,
        TEXTO,
    );

    escrever(
        em(0.42),
        &torrent.estado.to_string(),
        if torrent.erro.is_some() {
            ERRO
        } else {
            TEXTO_2
        },
    );

    let canal = Rect::from_min_max(
        pos2(em(0.58), area.center().y - 4.0),
        pos2(em(0.73), area.center().y + 4.0),
    );
    let mut cheio = canal;
    cheio.set_width(canal.width() * torrent.progresso());
    ui.painter()
        .rect_filled(canal, CornerRadius::same(4), CANAL);
    ui.painter()
        .rect_filled(cheio, CornerRadius::same(4), TURQUESA);
    escrever(em(0.74), &feito, TEXTO);
    escrever(em(0.80), &descida, TEXTO);
    escrever(em(0.90), &resta, TEXTO_2);
}
