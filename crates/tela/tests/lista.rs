use std::{path::PathBuf, time::Duration};

use correnteza_nucleo::{Config, Estado, Id, Rede, Resumo, Retrato};
use correnteza_tela::{Entrada, Tela};
use egui::accesskit::Role;
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

fn torrent(numero: u8, nome: &str, estado: Estado) -> Resumo {
    Resumo {
        id: Id([numero; 20]),
        nome: nome.into(),
        pasta: PathBuf::from("Downloads").join(nome),
        estado,
        erro: None,
        aguarda_escolha: false,
        tamanho: 200 << 20,
        baixado: 84 << 20,
        enviado: 0,
        descida: 1_258_291,
        subida: 0,
        resta: Some(Duration::from_secs(97)),
        pares: 3,
        ordem: numero.into(),
        canal: vec![],
        adicionado_em: 0,
        concluido_em: None,
    }
}

fn linhas(torrents: Vec<Resumo>) -> Vec<String> {
    let config = Config::nova(PathBuf::from("Downloads"), Rede::so_local(4252));
    let retrato = Retrato {
        serie: 1,
        torrents,
        descida: 0,
        subida: 0,
        config,
    };
    let mut tela = Tela::default();
    let mut janela = Harness::builder().with_size([960.0, 600.0]).build_ui(|ui| {
        let entrada = Entrada {
            retrato: &retrato,
            detalhe: None,
            previa: None,
            recusa: None,
            avisos: &[],
        };
        tela.desenhar(ui, &entrada);
    });
    janela.run();
    janela
        .query_all_by_role(Role::Row)
        .map(|linha| linha.accesskit_node().label().unwrap_or_default())
        .collect()
}

#[test]
fn cada_torrent_vira_uma_linha_com_nome_estado_progresso_velocidade_e_tempo() {
    let torrents = vec![
        torrent(1, "fotos-da-serra", Estado::Baixando),
        torrent(2, "distribuicao-exemplo.iso", Estado::NaFila),
    ];
    assert_eq!(
        linhas(torrents),
        [
            "fotos-da-serra, baixando, 42%, 1,2 MiB/s, restam 1 min 37 s",
            "distribuicao-exemplo.iso, na fila, 42%, 1,2 MiB/s, restam 1 min 37 s",
        ]
    );
}

#[test]
fn lista_vazia_nao_tem_linha() {
    assert!(linhas(vec![]).is_empty());
}
