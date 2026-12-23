//! Os arquivos de um torrent em árvore, com caixa de marcar em cada arquivo e em cada pasta.

use std::path::Path;

use egui::{Checkbox, Rect, ScrollArea, TextWrapMode, Ui, UiBuilder, Vec2, pos2};

use crate::{
    componentes,
    tema::{self, Tokens},
};

pub const LINHA: f32 = 24.0;
const RECUO: f32 = 18.0;

/// Montada uma vez por torrent: ordenar milhares de caminhos a cada quadro pesaria.
#[derive(Debug, Default)]
pub struct Arvore {
    /// Posição de cada arquivo na lista original, na ordem dos caminhos.
    ordem: Vec<usize>,
    linhas: Vec<Linha>,
}

#[derive(Debug, PartialEq, Eq)]
struct Linha {
    nome: String,
    nivel: usize,
    /// Trecho de `ordem` que a linha cobre: um arquivo, ou tudo o que há na pasta.
    de: usize,
    ate: usize,
    pasta: bool,
}

impl Arvore {
    pub fn montar(caminhos: &[&Path]) -> Self {
        let mut ordem: Vec<usize> = (0..caminhos.len()).collect();
        // Pela ordem de componentes, o que está numa pasta fica junto.
        ordem.sort_by_key(|posicao| caminhos[*posicao]);
        let mut linhas: Vec<Linha> = Vec::new();
        // Pastas abertas: o nome e a linha de cada uma.
        let mut abertas: Vec<(String, usize)> = Vec::new();
        for (lugar, posicao) in ordem.iter().enumerate() {
            let mut partes: Vec<String> = caminhos[*posicao]
                .iter()
                .map(|parte| parte.to_string_lossy().into_owned())
                .collect();
            let nome = partes.pop().unwrap_or_default();
            let comuns = abertas
                .iter()
                .zip(&partes)
                .take_while(|((aberta, _), parte)| aberta == *parte)
                .count();
            for (_, linha) in abertas.drain(comuns..) {
                linhas[linha].ate = lugar;
            }
            for parte in partes.into_iter().skip(comuns) {
                abertas.push((parte.clone(), linhas.len()));
                linhas.push(Linha {
                    nome: parte,
                    nivel: abertas.len() - 1,
                    de: lugar,
                    ate: lugar,
                    pasta: true,
                });
            }
            linhas.push(Linha {
                nome,
                nivel: abertas.len(),
                de: lugar,
                ate: lugar + 1,
                pasta: false,
            });
        }
        for (_, linha) in abertas {
            linhas[linha].ate = ordem.len();
        }
        Self { ordem, linhas }
    }

    /// `marcado` e `nota` recebem posições na lista original. Devolve os arquivos que a pessoa
    /// marcou ou desmarcou agora, com o valor novo.
    pub fn mostrar(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        altura: f32,
        marcado: impl Fn(usize) -> bool,
        nota: impl Fn(&[usize]) -> String,
    ) -> Option<(Vec<usize>, bool)> {
        let mut mudou = None;
        let base = ui.unique_id().with("arvore");
        let total = self.linhas.len();
        ScrollArea::vertical()
            .id_salt(base)
            .max_height(altura)
            .auto_shrink([false, true])
            .show_viewport(ui, |ui, janela| {
                ui.set_height(total as f32 * LINHA);
                let topo = ui.max_rect().top();
                // Uma linha a mais de cada lado, para o Tab ter para onde ir e a rolagem acompanhar.
                let primeira = ((janela.min.y / LINHA) as usize).saturating_sub(1);
                let ultima = ((janela.max.y / LINHA).ceil() as usize + 1).min(total);
                for indice in primeira..ultima {
                    let linha = &self.linhas[indice];
                    let area = Rect::from_min_size(
                        pos2(ui.max_rect().left(), topo + indice as f32 * LINHA),
                        Vec2::new(ui.max_rect().width(), LINHA),
                    );
                    let dentro = &self.ordem[linha.de..linha.ate];
                    let marcados = dentro.iter().filter(|posicao| marcado(**posicao)).count();
                    let mut marcada = marcados == dentro.len();
                    let nota =
                        ui.painter()
                            .layout_no_wrap(nota(dentro), tema::numero(), tokens.texto_2);
                    let mut caixa = area.shrink2(Vec2::new(4.0, 0.0));
                    caixa.min.x += linha.nivel as f32 * RECUO;
                    caixa.max.x -= nota.size().x + 12.0;
                    let lugar = UiBuilder::new().max_rect(caixa).scope_id(base.with(indice));
                    ui.scope_builder(lugar, |ui| {
                        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                        ui.spacing_mut().interact_size.y = LINHA;
                        let nome = if linha.pasta {
                            format!("{}/", linha.nome)
                        } else {
                            linha.nome.clone()
                        };
                        let resposta = ui.add(
                            Checkbox::new(&mut marcada, nome)
                                .indeterminate(marcados > 0 && marcados < dentro.len()),
                        );
                        componentes::foco(ui, tokens, &resposta);
                        if resposta.changed() {
                            mudou = Some((dentro.to_vec(), marcada));
                        }
                        resposta.on_hover_text(&linha.nome);
                    });
                    let x = area.right() - 4.0 - nota.size().x;
                    componentes::texto_centrado(ui, x, area, nota, tokens.texto_2);
                }
            });
        mudou
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pastas_agrupam_os_arquivos_de_dentro_em_qualquer_ordem_de_chegada() {
        let caminhos = [
            Path::new("som/b.flac"),
            Path::new("capa.jpg"),
            Path::new("som/extra/c.flac"),
            Path::new("som/a.flac"),
        ];
        let arvore = Arvore::montar(&caminhos);
        let linhas: Vec<_> = arvore
            .linhas
            .iter()
            .map(|linha| {
                let mut dentro = arvore.ordem[linha.de..linha.ate].to_vec();
                dentro.sort_unstable();
                (linha.nome.as_str(), linha.nivel, linha.pasta, dentro)
            })
            .collect();
        assert_eq!(
            linhas,
            [
                ("capa.jpg", 0, false, vec![1]),
                ("som", 0, true, vec![0, 2, 3]),
                ("a.flac", 1, false, vec![3]),
                ("b.flac", 1, false, vec![0]),
                ("extra", 1, true, vec![2]),
                ("c.flac", 2, false, vec![2]),
            ]
        );
    }
}
