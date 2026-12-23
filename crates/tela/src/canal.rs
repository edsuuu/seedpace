//! O canal de pedaços: 48 células que enchem de água conforme o torrent chega.

use std::{borrow::Cow, collections::HashMap};

use correnteza_nucleo::{Estado, Id, Resumo};
use egui::{Color32, Painter, Rect, Stroke, StrokeKind, pos2};

use crate::tema::Tokens;

pub const CELULAS: usize = 48;
const SEGUNDOS_DA_CHEGADA: f64 = 0.25;
const SEGUNDOS_DA_PASSADA: f64 = 0.7;

/// Água por célula. Sem o mapa do motor, enche da esquerda para a direita pelo progresso.
pub fn celulas(torrent: &Resumo) -> Cow<'_, [u8]> {
    if !torrent.canal.is_empty() {
        return Cow::Borrowed(&torrent.canal);
    }
    let cheio = torrent.progresso() * CELULAS as f32;
    let nivel = |indice| ((cheio - indice as f32).clamp(0.0, 1.0) * 255.0) as u8;
    Cow::Owned((0..CELULAS).map(nivel).collect())
}

pub fn cor_da_agua(estado: Estado, tokens: &Tokens) -> Color32 {
    match estado {
        Estado::Baixando | Estado::Concluido => tokens.turquesa,
        Estado::Semeando => tokens.semeando,
        Estado::Verificando => tokens.verificando,
        Estado::ComErro => tokens.erro,
        Estado::Parado | Estado::NaFila | Estado::BuscandoMetadados => tokens.texto_2,
    }
}

/// O que cada canal à vista mostrava no quadro anterior, para animar só o que mudou.
#[derive(Debug, Default)]
pub struct Canais {
    antes: HashMap<Id, Agua>,
    agora: HashMap<Id, Agua>,
}

#[derive(Debug)]
struct Agua {
    anterior: Vec<u8>,
    atual: Vec<u8>,
    chegou_em: f64,
    completo: bool,
    completou_em: f64,
}

impl Canais {
    /// Esquece os canais que saíram da vista: rolar 10.000 linhas não acumula memória.
    pub fn novo_quadro(&mut self) {
        self.antes = std::mem::take(&mut self.agora);
    }

    /// `celulas` são as do canal da linha ([`celulas`]) ou as do mapa grande do detalhe.
    pub fn desenhar(
        &mut self,
        pintor: &Painter,
        area: Rect,
        torrent: &Resumo,
        celulas: &[u8],
        tokens: &Tokens,
        reduzir_movimento: bool,
    ) {
        let agora = pintor.ctx().input(|entrada| entrada.time);
        let completo = matches!(torrent.estado, Estado::Semeando | Estado::Concluido);
        let mut agua = self.antes.remove(&torrent.id).unwrap_or_else(|| Agua {
            anterior: celulas.to_vec(),
            atual: celulas.to_vec(),
            chegou_em: f64::NEG_INFINITY,
            completo,
            completou_em: f64::NEG_INFINITY,
        });
        if agua.atual != celulas {
            agua.anterior = std::mem::replace(&mut agua.atual, celulas.to_vec());
            agua.chegou_em = agora;
        }
        if completo && !agua.completo {
            agua.completou_em = agora;
        }
        agua.completo = completo;

        let fracao = |desde: f64, duracao: f64| {
            if reduzir_movimento {
                return 1.0;
            }
            ((agora - desde) / duracao).clamp(0.0, 1.0) as f32
        };
        let chegada = fracao(agua.chegou_em, SEGUNDOS_DA_CHEGADA);
        let passada = fracao(agua.completou_em, SEGUNDOS_DA_PASSADA);
        if chegada < 1.0 || passada < 1.0 {
            pintor.ctx().request_repaint();
        }
        let cor = cor_da_agua(torrent.estado, tokens);
        pintar(pintor, area, &agua, (chegada, passada), cor, tokens);
        self.agora.insert(torrent.id, agua);
    }
}

/// Canal sem torrent: as células aparecem uma a uma, à espera.
pub fn desenhar_seco(pintor: &Painter, area: Rect, tokens: &Tokens) {
    let traco = Stroke::new(1.0, tokens.borda_controle);
    pintor.rect(area, 2, tokens.canal, traco, StrokeKind::Inside);
    let leito = area.shrink(1.0);
    for indice in 1..CELULAS {
        let x = leito.left() + leito.width() * indice as f32 / CELULAS as f32;
        pintor.vline(x, leito.y_range(), (1.0, tokens.superficie));
    }
}

fn pintar(
    pintor: &Painter,
    area: Rect,
    agua: &Agua,
    (chegada, passada): (f32, f32),
    cor: Color32,
    tokens: &Tokens,
) {
    pintor.rect(
        area,
        2,
        tokens.canal,
        Stroke::new(1.0, tokens.borda_controle),
        StrokeKind::Inside,
    );
    let leito = area.shrink(1.0);
    let total = agua.atual.len();
    let celula = |indice: usize| {
        let atual = f32::from(agua.atual[indice]);
        let anterior = agua.anterior.get(indice).copied().map_or(atual, f32::from);
        let nivel = anterior + (atual - anterior) * chegada;
        // Acende quem acabou de receber água e, ao concluir, quem está na crista da passada.
        let recem = if atual > anterior { 1.0 - chegada } else { 0.0 };
        let crista = passada * (total as f32 + 12.0) - indice as f32;
        let na_crista = passada < 1.0 && (0.0..12.0).contains(&crista);
        let brilho = if na_crista { 1.0 } else { recem };
        (nivel, brilho)
    };
    // Células vizinhas iguais viram um retângulo só: menos vértices e nenhuma emenda.
    let mut inicio = 0;
    while inicio < total {
        let (nivel, brilho) = celula(inicio);
        let mut fim = inicio + 1;
        while fim < total && celula(fim) == (nivel, brilho) {
            fim += 1;
        }
        if nivel > 0.0 {
            let x = |indice: usize| leito.left() + leito.width() * indice as f32 / total as f32;
            // Um pedaço perdido no meio ainda precisa aparecer.
            let altura = (leito.height() * nivel / 255.0).max(2.0);
            let coluna = Rect::from_min_max(
                pos2(x(inicio), leito.bottom() - altura),
                pos2(x(fim), leito.bottom()),
            );
            pintor.rect_filled(coluna, 0.0, cor.lerp_to_gamma(tokens.texto, brilho * 0.6));
        }
        inicio = fim;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn torrent(baixado: u64, canal: Vec<u8>) -> Resumo {
        Resumo {
            id: Id([1; 20]),
            nome: "fotos-da-serra".into(),
            pasta: PathBuf::new(),
            estado: Estado::Baixando,
            erro: None,
            aguarda_escolha: false,
            tamanho: 96,
            baixado,
            enviado: 0,
            descida: 0,
            subida: 0,
            resta: None,
            pares: 0,
            ordem: 0,
            canal,
            adicionado_em: 0,
            concluido_em: None,
        }
    }

    #[test]
    fn sem_mapa_enche_pela_esquerda_e_com_mapa_usa_o_do_motor() {
        let metade = torrent(49, vec![]);
        let celulas_da_metade = celulas(&metade);
        assert_eq!(celulas_da_metade.len(), CELULAS);
        assert!(celulas_da_metade[..24].iter().all(|nivel| *nivel == 255));
        assert_eq!(celulas_da_metade[24], 127);
        assert!(celulas_da_metade[25..].iter().all(|nivel| *nivel == 0));
        assert_eq!(*celulas(&torrent(49, vec![0, 255, 7])), [0, 255, 7]);
    }
}
