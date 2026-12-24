//! O que a pessoa faz na lista, com mouse, teclado e leitor de tela.

mod apoio;

use std::time::{Duration, Instant};

use apoio::{abrir, linhas, muitos, pedidos, selecionadas, sessao, torrent};
use correnteza_nucleo::{Estado, Fonte, Tema};
use correnteza_tela::Pedido;
use egui::{Event, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};

const JANELA: [f32; 2] = [1280.0, 800.0];

fn tres() -> Vec<correnteza_nucleo::Resumo> {
    vec![
        torrent(1, "um", Estado::Baixando),
        torrent(2, "dois", Estado::Semeando),
        torrent(3, "tres", Estado::Parado),
    ]
}

#[test]
fn linha_diz_nome_estado_progresso_velocidade_e_tempo() {
    let mut baixando = torrent(1, "fotos-da-serra", Estado::Baixando);
    baixando.descida = 1_258_291;
    baixando.resta = Some(Duration::from_secs(97));
    let mut preso = torrent(2, "disco", Estado::Baixando);
    preso.pares = 0;
    let mut com_erro = torrent(3, "mapas", Estado::ComErro);
    com_erro.erro = Some("disco cheio".into());
    let janela = abrir(vec![baixando, preso, com_erro], Tema::Escuro, JANELA, 1.0);
    let nomes: Vec<String> = linhas(&janela).into_iter().map(|(nome, _)| nome).collect();
    assert_eq!(
        nomes,
        [
            "fotos-da-serra, baixando, 42%, 1,2 MiB/s, restam 1 min 37 s",
            "disco, baixando, sem pares, 42%, 0 B/s",
            "mapas, com erro, 42%, disco cheio",
        ]
    );
}

#[test]
fn nenhum_controle_fica_sem_nome_e_a_lista_diz_o_total() {
    for torrents in [vec![], sessao(), muitos(10_000)] {
        let total = torrents.len();
        let janela = abrir(torrents, Tema::Escuro, [960.0, 600.0], 1.0);
        assert_eq!(janela.unnamed_widgets(), Vec::<String>::new());
        if total > 0 {
            let lista = janela.get_by_role(Role::Grid);
            assert_eq!(lista.accesskit_node().label().as_deref(), Some("Torrents"));
            assert_eq!(lista.accesskit_node().data().row_count(), Some(total));
        }
    }
}

#[test]
fn setas_home_end_e_paginas_andam_e_mantem_a_linha_a_vista() {
    let mut janela = abrir(muitos(10_000), Tema::Escuro, JANELA, 1.0);
    let mut ir = |tecla, esperado: &str| {
        janela.key_press(tecla);
        janela.run();
        let escolhidas = selecionadas(&janela);
        assert_eq!(escolhidas.len(), 1, "{tecla:?}: {escolhidas:?}");
        assert!(
            escolhidas[0].ends_with(esperado),
            "{tecla:?}: {escolhidas:?}"
        );
        let em_foco = janela
            .query_all_by_role(Role::Row)
            .find(|linha| linha.is_focused())
            .and_then(|linha| linha.accesskit_node().label());
        assert!(em_foco.is_some_and(|nome| nome.starts_with(&escolhidas[0])));
    };
    ir(Key::ArrowDown, "-00000");
    ir(Key::ArrowDown, "-00001");
    ir(Key::ArrowDown, "-00002");
    ir(Key::ArrowUp, "-00001");
    ir(Key::End, "-09999");
    ir(Key::ArrowDown, "-09999");
    ir(Key::Home, "-00000");
    ir(Key::ArrowUp, "-00000");
    ir(Key::PageDown, "-00012");
    ir(Key::PageDown, "-00024");
    ir(Key::PageUp, "-00012");
}

#[test]
fn shift_estende_comando_a_seleciona_tudo_e_clique_com_modificador_soma() {
    let mut janela = abrir(tres(), Tema::Escuro, JANELA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    janela.run();
    assert_eq!(selecionadas(&janela), ["um", "dois"]);

    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.run();
    assert_eq!(selecionadas(&janela), ["um", "dois", "tres"]);

    janela.get_by_label_contains("um, ").click();
    janela.run();
    assert_eq!(selecionadas(&janela), ["um"]);
    janela
        .get_by_label_contains("tres, ")
        .click_modifiers(Modifiers::COMMAND);
    janela.run();
    assert_eq!(selecionadas(&janela), ["um", "tres"]);
    janela.get_by_label_contains("um, ").click();
    janela.run();
    janela
        .get_by_label_contains("tres, ")
        .click_modifiers(Modifiers::SHIFT);
    janela.run();
    assert_eq!(selecionadas(&janela), ["um", "dois", "tres"]);
}

#[test]
fn espaco_pausa_quem_anda_e_retoma_quando_ninguem_anda() {
    let torrents = tres();
    let [um, dois, tres_] = [torrents[0].id, torrents[1].id, torrents[2].id];
    let mut janela = abrir(torrents, Tema::Escuro, JANELA, 1.0);
    janela.key_press(Key::Space);
    janela.run();
    assert_eq!(pedidos(&mut janela), [], "nada selecionado, nada a fazer");

    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.key_press(Key::Space);
    janela.run();
    assert_eq!(
        pedidos(&mut janela),
        [Pedido::Pausar(um), Pedido::Pausar(dois)]
    );
    janela.key_press(Key::End);
    janela.run();
    janela.key_press(Key::Space);
    janela.run();
    assert_eq!(pedidos(&mut janela), [Pedido::Retomar(tres_)]);
}

#[test]
fn delete_confirma_antes_e_esc_desiste() {
    let torrents = tres();
    let um = torrents[0].id;
    let mut janela = abrir(torrents, Tema::Escuro, JANELA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press(Key::Delete);
    janela.run();
    let dialogo = janela.get_by_role(Role::Dialog).accesskit_node().label();
    assert_eq!(dialogo.as_deref(), Some("Remover este torrent?"));
    janela.key_press(Key::Escape);
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
    assert_eq!(pedidos(&mut janela), []);

    // Enter logo depois de abrir cai em "Cancelar".
    janela.key_press(Key::Delete);
    janela.run();
    janela.key_press(Key::Enter);
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
    assert_eq!(pedidos(&mut janela), []);

    janela.key_press(Key::Delete);
    janela.run();
    // "Remover" vem depois de "Cancelar", na leitura e no Tab.
    janela.key_press(Key::Tab);
    janela.run();
    janela.key_press(Key::Enter);
    janela.run();
    assert_eq!(pedidos(&mut janela), [Pedido::Remover(um, false)]);
}

#[test]
fn dialogo_aberto_segura_o_teclado_da_lista() {
    let mut janela = abrir(tres(), Tema::Escuro, JANELA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press(Key::Delete);
    janela.run();
    janela.key_press(Key::ArrowDown);
    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.key_press(Key::Escape);
    janela.run();
    assert_eq!(selecionadas(&janela), ["um"]);
}

#[test]
fn filtro_pelo_teclado_solta_quem_sumiu_e_esc_volta_para_a_lista() {
    let mut janela = abrir(tres(), Tema::Escuro, JANELA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press_modifiers(Modifiers::COMMAND, Key::F);
    janela.run();
    janela.event(Event::Text("DOI".into()));
    janela.run();
    assert_eq!(linhas(&janela).len(), 1);
    assert_eq!(
        selecionadas(&janela),
        [""; 0],
        "o escondido saiu da seleção"
    );
    // Dentro do campo, apagar é do texto.
    janela.key_press(Key::Backspace);
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());

    janela.event(Event::Text("xyz".into()));
    janela.run();
    assert!(janela.query_by_label("Nada por aqui").is_some());
    janela.key_press(Key::Escape);
    janela.run();
    assert_eq!(linhas(&janela).len(), 3);
    janela.key_press(Key::ArrowDown);
    janela.run();
    assert_eq!(selecionadas(&janela).len(), 1);
}

#[test]
fn colar_aceita_magnet_e_explica_quando_nao_e() {
    let mut janela = abrir(vec![], Tema::Escuro, JANELA, 1.0);
    // O diálogo de um magnet gira enquanto busca, e pediria quadro novo para sempre.
    janela.state_mut().retrato.config.reduzir_movimento = true;
    let magnet = "magnet:?xt=urn:btih:00ff4a5b6c7d8e9f000102030405060708090a0b";
    janela.event(Event::Paste(format!(" {magnet}\n")));
    janela.run();
    assert_eq!(
        pedidos(&mut janela),
        [Pedido::Previa(Fonte::Magnet(magnet.into()))]
    );
    // "Deixar buscando" fecha o diálogo sem cancelar.
    janela.get_by_label("Deixar buscando").click();
    janela.run();
    janela.event(Event::Paste("çççççççççç".into()));
    janela.run();
    assert_eq!(pedidos(&mut janela), []);
    assert!(janela.query_by_label_contains("não é um magnet").is_some());
}

#[test]
fn botoes_atalhos_e_ajustes_pedem_ao_app() {
    let mut janela = abrir(vec![], Tema::Escuro, JANELA, 1.0);
    janela.get_by_label("Abrir .torrent").click();
    janela.run();
    janela.key_press_modifiers(Modifiers::COMMAND, Key::O);
    janela.run();
    assert_eq!(
        pedidos(&mut janela),
        [Pedido::EscolherTorrents, Pedido::EscolherTorrents]
    );

    janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    janela.run();
    janela.get_by_label("Tema claro").click();
    janela.run();
    assert_eq!(pedidos(&mut janela), [], "nada vale antes de salvar");
    janela.get_by_label("Salvar").click();
    janela.run();
    let mut esperada = janela.state().retrato.config.clone();
    esperada.tema = Tema::Claro;
    assert_eq!(pedidos(&mut janela), [Pedido::Configurar(esperada)]);
}

#[test]
fn estados_filtram_e_o_cabecalho_ordena_e_volta_para_a_fila() {
    let mut janela = abrir(tres(), Tema::Escuro, JANELA, 1.0);
    janela.get_by_label("Parados, 1").click();
    janela.run();
    assert_eq!(linhas(&janela).len(), 1);
    janela.get_by_label("Todos, 3").click();
    janela.run();

    let mut ordenar = |esperado: [&str; 3]| {
        janela
            .get_by_role_and_label(Role::ColumnHeader, "Nome")
            .click();
        janela.run();
        let nomes: Vec<String> = linhas(&janela)
            .into_iter()
            .map(|(nome, _)| nome.split(',').next().unwrap().to_owned())
            .collect();
        assert_eq!(nomes, esperado);
    };
    ordenar(["dois", "tres", "um"]);
    ordenar(["um", "tres", "dois"]);
    ordenar(["um", "dois", "tres"]);
}

#[test]
fn tab_percorre_tudo_e_a_lista_ocupa_uma_parada_so() {
    let mut janela = abrir(sessao(), Tema::Escuro, JANELA, 1.0);
    let mut paradas = vec![];
    for _ in 0..40 {
        janela.key_press(Key::Tab);
        janela.run();
        let em_foco = janela
            .root()
            .children_recursive()
            .find(|no| no.accesskit_node().is_focused())
            .map(|no| no.accesskit_node().label().unwrap_or_default());
        let Some(em_foco) = em_foco else { continue };
        if paradas.first() == Some(&em_foco) {
            break;
        }
        paradas.push(em_foco);
    }
    for esperada in [
        "Abrir .torrent",
        "Colar magnet",
        "Ajustes",
        "Filtrar por nome",
        "Todos, 15",
        "Com erro, 1",
        "Nome",
        "Tamanho",
    ] {
        assert!(
            paradas.iter().any(|parada| parada == esperada),
            "{esperada} fora do Tab: {paradas:?}"
        );
    }
    let na_lista = paradas
        .iter()
        .filter(|parada| parada.contains(", baixando"))
        .count();
    assert_eq!(na_lista, 1, "{paradas:?}");
}

/// Seleciona pelo teclado e rola com a roda até a seleção sair da vista.
fn selecionar_e_rolar_para_longe(janela: &mut apoio::Janela, atalho: (Modifiers, Key)) {
    janela.key_press_modifiers(atalho.0, atalho.1);
    janela.run();
    janela.hover_at(egui::pos2(640.0, 400.0));
    janela.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -3000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    // A roda desliza por alguns quadros.
    janela.run_steps(12);
    assert!(
        !linhas(janela)
            .iter()
            .any(|(nome, _)| nome.contains("-00000,")),
        "a roda não tirou a linha da vista"
    );
}

fn linha_em_foco(janela: &apoio::Janela) -> Option<String> {
    janela
        .query_all_by_role(Role::Row)
        .find(|linha| linha.is_focused())
        .and_then(|linha| linha.accesskit_node().label())
}

fn tab_ate_a_lista(janela: &mut apoio::Janela, modificador: Modifiers) -> String {
    for _ in 0..40 {
        janela.key_press_modifiers(modificador, Key::Tab);
        janela.run();
        if let Some(linha) = linha_em_foco(janela) {
            return linha;
        }
    }
    panic!("o Tab não chegou à lista");
}

#[test]
fn tab_depois_de_rolar_volta_para_a_linha_em_que_as_teclas_agem() {
    for modificador in [Modifiers::NONE, Modifiers::SHIFT] {
        let torrents = muitos(10_000);
        let primeiro = torrents[0].id;
        let mut janela = abrir(torrents, Tema::Escuro, JANELA, 1.0);
        selecionar_e_rolar_para_longe(&mut janela, (Modifiers::NONE, Key::ArrowDown));

        let em_foco = tab_ate_a_lista(&mut janela, modificador);
        assert!(em_foco.contains("-00000,"), "{modificador:?}: {em_foco}");
        assert_eq!(selecionadas(&janela).len(), 1);
        janela.key_press(Key::Space);
        janela.run();
        assert_eq!(pedidos(&mut janela), [Pedido::Pausar(primeiro)]);
        janela.key_press(Key::ArrowDown);
        janela.run();
        let em_foco = linha_em_foco(&janela).expect("a seta mantém o foco na lista");
        assert!(em_foco.contains("-00001,"), "{em_foco}");
    }
}

#[test]
fn tab_depois_de_rolar_nao_desfaz_a_selecao_multipla() {
    let mut janela = abrir(muitos(200), Tema::Escuro, JANELA, 1.0);
    selecionar_e_rolar_para_longe(&mut janela, (Modifiers::COMMAND, Key::A));
    tab_ate_a_lista(&mut janela, Modifiers::NONE);
    assert!(janela.query_by_label("200 selecionados").is_some());
}

#[test]
fn esc_no_filtro_volta_para_a_linha_mesmo_longe_do_comeco() {
    let mut janela = abrir(muitos(10_000), Tema::Escuro, JANELA, 1.0);
    janela.key_press_modifiers(Modifiers::COMMAND, Key::F);
    janela.run();
    janela.event(Event::Text("-00500".into()));
    janela.run();
    janela.get_by_label_contains("-00500,").click();
    janela.key_press_modifiers(Modifiers::COMMAND, Key::F);
    janela.run();
    janela.key_press(Key::Escape);
    janela.run();
    let em_foco = linha_em_foco(&janela).expect("Esc devolve o foco à lista");
    assert!(em_foco.contains("-00500,"), "{em_foco}");
    assert_eq!(selecionadas(&janela).len(), 1);
}

#[test]
fn fechar_o_dialogo_depois_de_rolar_volta_para_a_linha() {
    let mut janela = abrir(muitos(10_000), Tema::Escuro, JANELA, 1.0);
    selecionar_e_rolar_para_longe(&mut janela, (Modifiers::NONE, Key::ArrowDown));
    janela.key_press(Key::Delete);
    janela.run();
    janela.key_press(Key::Escape);
    janela.run();
    let em_foco = linha_em_foco(&janela).expect("o foco volta para a lista");
    assert!(em_foco.contains("-00000,"), "{em_foco}");
}

#[test]
fn leitor_de_tela_que_foca_uma_linha_passa_a_agir_nela() {
    let torrents = muitos(10_000);
    let mut janela = abrir(torrents.clone(), Tema::Escuro, JANELA, 1.0);
    selecionar_e_rolar_para_longe(&mut janela, (Modifiers::NONE, Key::ArrowDown));
    let (primeira, _) = linhas(&janela).remove(0);
    janela.get_by_label(&primeira).focus();
    janela.run();
    assert_eq!(linha_em_foco(&janela), Some(primeira.clone()));
    let nome = primeira.split(',').next().unwrap();
    assert_eq!(selecionadas(&janela), [nome]);
    janela.key_press(Key::Delete);
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_some());
    janela.key_press(Key::Tab);
    janela.run();
    janela.key_press(Key::Enter);
    janela.run();
    let alvo = torrents
        .iter()
        .find(|torrent| torrent.nome == nome)
        .unwrap();
    assert_eq!(pedidos(&mut janela), [Pedido::Remover(alvo.id, false)]);
}

#[test]
fn a_agua_so_pede_quadro_novo_enquanto_algo_muda() {
    let mut torrents = vec![torrent(1, "um", Estado::Baixando)];
    torrents[0].canal = vec![0; 48];
    let mut janela = abrir(torrents, Tema::Escuro, JANELA, 1.0);
    let parada = |janela: &apoio::Janela| {
        janela.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
            > Duration::from_secs(1)
    };
    assert!(parada(&janela), "sem novidade a janela não redesenha");

    let chegou = |janela: &mut apoio::Janela, nivel| {
        janela.state_mut().retrato.serie += 1;
        janela.state_mut().retrato.torrents[0].canal = vec![nivel; 48];
        janela.step();
    };
    chegou(&mut janela, 128);
    assert!(!parada(&janela), "pedaço chegou: a célula acende");
    janela.run();
    assert!(parada(&janela));

    janela.state_mut().retrato.config.reduzir_movimento = true;
    janela.run();
    chegou(&mut janela, 255);
    assert!(parada(&janela), "movimento reduzido: muda sem transição");
}

#[test]
fn dez_mil_linhas_custam_menos_de_4_ms_por_quadro() {
    let mut janela = abrir(muitos(10_000), Tema::Escuro, [1600.0, 1000.0], 1.0);
    // Só as linhas à vista são desenhadas. Contar não depende da carga da máquina; cronometrar depende.
    let desenhadas = janela.query_all_by_role(Role::Row).count();
    assert!(
        (1..100).contains(&desenhadas),
        "{desenhadas} linhas desenhadas"
    );
    let medir = |janela: &mut apoio::Janela, novo_retrato: bool| {
        let inicio = Instant::now();
        for _ in 0..100 {
            janela.state_mut().retrato.serie += u64::from(novo_retrato);
            janela.step();
        }
        inicio.elapsed() / 100
    };
    let parado = medir(&mut janela, false);
    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.run();
    let tudo_selecionado = medir(&mut janela, false);
    let retrato_novo = medir(&mut janela, true);
    println!(
        "10.000 linhas, por quadro: {parado:?}; tudo selecionado: {tudo_selecionado:?}; retrato novo: {retrato_novo:?}"
    );
    // O teto que vale é o do release. Em debug, com a máquina disputada, um quadro já levou 350 ms: só pega travamento.
    let teto = Duration::from_millis(if cfg!(debug_assertions) { 2000 } else { 4 });
    let pior = parado.max(tudo_selecionado).max(retrato_novo);
    assert!(pior < teto, "{pior:?}");
}

#[test]
fn janela_minuscula_nao_derruba_a_tela() {
    for tamanho in [[375.0, 200.0], [120.0, 60.0]] {
        abrir(sessao(), Tema::Claro, tamanho, 1.0);
        abrir(vec![], Tema::Claro, tamanho, 1.0);
    }
}
