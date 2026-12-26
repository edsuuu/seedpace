//! Adicionar, remover, ajustes, avisos e o painel de detalhe, com teclado e leitor de tela.

mod support;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use egui::{DroppedFile, Event, HoveredFile, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use seedpace_core::{AddOptions, Error, Id, Source, State, Theme};
use seedpace_ui::{Preexisting, Request};
use support::{Window, details, open, preview, requests, session, torrent};

const JANELA: [f32; 2] = [1280.0, 800.0];
const MINIMA: [f32; 2] = [960.0, 600.0];

fn abrir_o_dialogo(janela: &mut Window, fontes: Vec<Source>) {
    janela.state_mut().screen.open(fontes);
    janela.run();
}

fn arquivo(name: &str) -> Source {
    Source::File(PathBuf::from(name))
}

/// A prévia chegou.
fn responder_previa(janela: &mut Window) {
    janela.state_mut().preview = Some(Ok(preview()));
    janela.run();
}

fn adicao() -> AddOptions {
    AddOptions {
        dir: PathBuf::from("Downloads"),
        ..AddOptions::default()
    }
}

fn rotulo_do_dialogo(janela: &Window) -> Option<String> {
    janela
        .query_by_role(Role::Dialog)
        .and_then(|dialogo| dialogo.accesskit_node().label())
}

fn tem(janela: &Window, text: &str) -> bool {
    janela.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn adicionar_pede_a_previa_mostra_a_pasta_final_e_enter_confirma() {
    let mut janela = open(vec![], Theme::Dark, MINIMA, 1.0);
    abrir_o_dialogo(&mut janela, vec![arquivo("fotos.torrent")]);
    assert_eq!(
        requests(&mut janela),
        [Request::Preview(arquivo("fotos.torrent"))]
    );
    assert!(tem(&janela, "Lendo o torrent"));

    responder_previa(&mut janela);
    assert_eq!(
        rotulo_do_dialogo(&janela).as_deref(),
        Some("Adicionar torrent")
    );
    let destination = Path::new("Downloads").join("fotos-da-serra");
    assert!(tem(&janela, &format!("Vai para {}", destination.display())));
    assert!(tem(&janela, "Escolhidos: 3 de 3"));
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new());

    janela.key_press(Key::Enter);
    janela.run();
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, adicao())]
    );
    assert!(tem(&janela, "Adicionando"));
    janela.state_mut().reply = Some(Ok(()));
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn desmarcar_a_pasta_tira_os_de_dentro_da_soma_e_do_pedido() {
    let mut janela = open(vec![], Theme::Dark, JANELA, 1.0);
    abrir_o_dialogo(&mut janela, vec![arquivo("fotos.torrent")]);
    responder_previa(&mut janela);
    requests(&mut janela);
    janela.get_by_label("dia 2/").click();
    janela.run();
    assert!(tem(&janela, "Escolhidos: 2 de 3"));
    janela.get_by_label("Adicionar parado").click();
    janela.get_by_label("No topo da fila").click();
    janela.run();
    janela.get_by_label("Adicionar").click();
    janela.run();
    let esperada = AddOptions {
        files: Some(vec![0, 1]),
        stopped: true,
        at_top: true,
        ..adicao()
    };
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, esperada)]
    );
}

#[test]
fn arquivos_que_ja_existem_pedem_a_caixa_marcada_antes_de_seguir() {
    let mut janela = open(vec![], Theme::Dark, MINIMA, 1.0);
    abrir_o_dialogo(&mut janela, vec![arquivo("fotos.torrent")]);
    responder_previa(&mut janela);
    janela.key_press(Key::Enter);
    janela.run();
    requests(&mut janela);
    janela.state_mut().reply = Some(Err(Error::DestinationOccupied {
        existing: vec![PathBuf::from("Downloads/fotos-da-serra/trilha.raw")],
    }));
    janela.run();
    janela.state_mut().reply = None;
    janela.run();
    assert!(tem(&janela, "Já existe 1 arquivo"));
    assert!(tem(&janela, "trilha.raw"));
    let marcada = janela.get_by_label("Usar os arquivos que já estão aqui");
    assert_eq!(
        marcada.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    assert!(
        janela
            .get_by_label("Adicionar")
            .accesskit_node()
            .is_disabled()
    );

    marcada.click();
    janela.run();
    janela.get_by_label("Adicionar").click();
    janela.run();
    let esperada = AddOptions {
        use_existing: true,
        ..adicao()
    };
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, esperada)]
    );
}

#[test]
fn arquivo_maior_e_destino_de_outro_nao_tem_saida_ate_mudar_a_pasta() {
    let dono = torrent(9, "outro-torrent", State::Stopped);
    let recusas = [
        (
            Error::FileLarger {
                path: PathBuf::from("Downloads/fotos-da-serra/trilha.raw"),
            },
            "é maior que o do torrent",
        ),
        (
            Error::DestinationOwned {
                path: PathBuf::from("Downloads/fotos-da-serra/trilha.raw"),
                owner: dono.id,
            },
            "já é do torrent “outro-torrent”",
        ),
    ];
    for (recusa, frase) in recusas {
        let mut janela = open(vec![dono.clone()], Theme::Dark, JANELA, 1.0);
        abrir_o_dialogo(&mut janela, vec![arquivo("fotos.torrent")]);
        responder_previa(&mut janela);
        janela.get_by_label("Adicionar").click();
        janela.run();
        janela.state_mut().reply = Some(Err(recusa));
        janela.run();
        assert!(tem(&janela, frase), "{frase}");
        assert!(
            janela
                .get_by_label("Adicionar")
                .accesskit_node()
                .is_disabled()
        );
        assert!(
            janela
                .query_by_label("Usar os arquivos que já estão aqui")
                .is_none()
        );
        janela
            .get_by_role_and_label(Role::TextInput, "Salvar em")
            .focus();
        janela.run();
        janela.event(Event::Text("x".into()));
        janela.run();
        assert!(!tem(&janela, frase), "a recusa era da outra pasta");
        assert!(
            !janela
                .get_by_label("Adicionar")
                .accesskit_node()
                .is_disabled()
        );
    }
}

#[test]
fn torrent_recusado_mostra_o_motivo() {
    let mut janela = open(vec![], Theme::Dark, JANELA, 1.0);
    abrir_o_dialogo(&mut janela, vec![arquivo("ruim.torrent")]);
    janela.state_mut().preview = Some(Err(Error::InvalidTorrent("não é bencode".into())));
    janela.run();
    assert_eq!(
        rotulo_do_dialogo(&janela).as_deref(),
        Some("Não deu para abrir")
    );
    assert!(tem(&janela, "torrent inválido: não é bencode"));
    janela.key_press(Key::Enter);
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn varios_de_uma_vez_abrem_um_de_cada_vez_e_o_repetido_entra_uma() {
    let mut janela = open(vec![], Theme::Dark, JANELA, 1.0);
    let fontes = vec![
        arquivo("um.torrent"),
        arquivo("dois.torrent"),
        arquivo("um.torrent"),
        arquivo("tres.torrent"),
    ];
    abrir_o_dialogo(&mut janela, fontes);
    for (atual, name) in ["um.torrent", "dois.torrent", "tres.torrent"]
        .iter()
        .enumerate()
    {
        assert_eq!(requests(&mut janela), [Request::Preview(arquivo(name))]);
        assert!(tem(&janela, &format!("{} de 3", atual + 1)));
        janela.state_mut().preview = None;
        janela.key_press(Key::Escape);
        janela.run();
    }
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn cancelar_a_busca_de_um_magnet_desiste_e_deixar_buscando_nao() {
    let magnet = Source::Magnet("magnet:?xt=urn:btih:00ff".into());
    for (button, esperado) in [
        ("Cancelar busca", vec![Request::Abandon(magnet.clone())]),
        ("Deixar buscando", vec![]),
    ] {
        let mut janela = open(vec![], Theme::Dark, JANELA, 1.0);
        // Sem o giro, que pede quadro novo para sempre.
        janela.state_mut().snapshot.config.reduce_motion = true;
        abrir_o_dialogo(&mut janela, vec![magnet.clone()]);
        requests(&mut janela);
        janela.get_by_label(button).click();
        janela.run();
        assert_eq!(requests(&mut janela), esperado, "{button}");
        assert!(janela.query_by_role(Role::Dialog).is_none());
    }
}

#[derive(Debug)]
struct Solto(PathBuf);

impl DroppedFile for Solto {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("a tela não lê arquivo".into())
    }
}

#[test]
fn soltar_na_janela_abre_os_torrents_e_diz_o_que_ficou_de_fora() {
    let mut janela = open(vec![], Theme::Dark, JANELA, 1.0);
    janela
        .input_mut()
        .hovered_files
        .push(HoveredFile::default());
    janela.step();
    let soltos = ["a.TORRENT", "foto.jpg"].map(|name| Arc::new(Solto(name.into())) as _);
    janela.input_mut().hovered_files.clear();
    janela.input_mut().dropped_files.extend(soltos);
    janela.run();
    assert_eq!(
        requests(&mut janela),
        [Request::Preview(arquivo("a.TORRENT"))]
    );
    janela.key_press(Key::Escape);
    janela.run();
    assert!(tem(&janela, "“foto.jpg” não é um arquivo .torrent"));
}

#[test]
fn remover_apagando_mostra_o_que_fica_antes_de_deixar_confirmar() {
    let torrents = vec![torrent(1, "um", State::Seeding)];
    let id = torrents[0].id;
    let mut janela = open(torrents, Theme::Dark, MINIMA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press(Key::Delete);
    janela.run();
    let checkbox = janela.get_by_label("Apagar também os arquivos");
    assert_eq!(
        checkbox.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    checkbox.click();
    janela.run();
    assert_eq!(requests(&mut janela), [Request::CheckRemoval(vec![id])]);
    let confirmar = janela.get_by_label("Remover e apagar");
    assert!(confirmar.accesskit_node().is_disabled());

    janela.state_mut().preexisting = Some(Preexisting {
        erased: vec![],
        kept: vec![PathBuf::from("Downloads/um/notas.txt")],
    });
    janela.run();
    assert!(tem(&janela, "não foi escolhido e fica"));
    assert!(tem(&janela, "notas.txt"));
    janela.get_by_label("Remover e apagar").click();
    janela.run();
    assert_eq!(requests(&mut janela), [Request::Remove(id, true)]);
}

#[test]
fn remover_apagando_avisa_o_que_ja_estava_na_pasta_e_tambem_sai() {
    for (quantos, notice) in [
        (1, "1 arquivo que já estava na pasta também será apagado"),
        (
            3,
            "3 arquivos que já estavam na pasta também serão apagados",
        ),
    ] {
        let torrents = vec![torrent(1, "album", State::Seeding)];
        let mut janela = open(torrents, Theme::Dark, MINIMA, 1.0);
        janela.key_press(Key::ArrowDown);
        janela.key_press(Key::Delete);
        janela.run();
        janela.get_by_label("Apagar também os arquivos").click();
        janela.run();
        janela.state_mut().preexisting = Some(Preexisting {
            erased: (1..=quantos)
                .map(|number| PathBuf::from(format!("Downloads/album/meu-{number}.txt")))
                .collect(),
            kept: vec![],
        });
        janela.run();
        assert!(tem(&janela, "Os arquivos deste torrent serão apagados"));
        assert!(tem(&janela, notice), "{notice}");
        assert!(tem(&janela, "meu-1.txt"));
        assert!(!tem(&janela, "Correnteza baixou"));
        assert!(!tem(&janela, "Os baixados"));
    }
}

#[test]
fn ajustes_gravam_o_que_foi_digitado_e_mostram_a_recusa() {
    let mut janela = open(vec![], Theme::Dark, MINIMA, 1.0);
    janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    janela.run();
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new());
    let mut digitar = |field: &str, text: &str| {
        janela.get_by_label(field).focus();
        janela.run();
        janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
        janela.event(Event::Text(text.into()));
        janela.run();
    };
    digitar("Limite de descida por segundo", "2M");
    digitar("Semear até o ratio", "1,5");
    digitar("Porta", "4253");
    digitar("Downloads ao mesmo tempo", "muitos");
    janela.get_by_label("Salvar").click();
    janela.run();
    assert!(tem(&janela, "digite um número"));
    assert_eq!(requests(&mut janela), []);

    janela.get_by_label("Downloads ao mesmo tempo").focus();
    janela.run();
    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.event(Event::Text("5".into()));
    janela.run();
    janela.get_by_label("DHT").click();
    janela.get_by_label("Salvar").click();
    janela.run();
    let mut esperada = janela.state().snapshot.config.clone();
    esperada.max_downloading = 5;
    esperada.down_limit = Some(2 << 20);
    esperada.ratio_target = Some(1.5);
    esperada.network.port = 4253;
    esperada.network.dht = true;
    assert_eq!(requests(&mut janela), [Request::Configure(esperada)]);

    janela.state_mut().reply = Some(Err(Error::Engine("não serve".into())));
    janela.run();
    assert!(tem(&janela, "não serve"));
    assert_eq!(rotulo_do_dialogo(&janela).as_deref(), Some("Ajustes"));
    janela.state_mut().reply = None;
    janela.get_by_label("Salvar").click();
    janela.run();
    janela.state_mut().reply = Some(Ok(()));
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn aviso_abre_por_inteiro_e_pode_ser_limpo() {
    let mut janela = open(session(), Theme::Dark, MINIMA, 1.0);
    janela.state_mut().notices = vec!["estes arquivos não foram apagados:\n  a: negado".into()];
    janela.run();
    janela.get_by_role(Role::Alert).click();
    janela.run();
    assert_eq!(rotulo_do_dialogo(&janela).as_deref(), Some("Avisos"));
    janela.get_by_label("Limpar avisos").click();
    janela.run();
    assert_eq!(requests(&mut janela), [Request::ClearNotices]);
}

#[test]
fn detalhe_segue_a_selecao() {
    let torrents = vec![
        torrent(1, "um", State::Downloading),
        torrent(2, "dois", State::Stopped),
    ];
    let ids: Vec<Id> = torrents.iter().map(|torrent| torrent.id).collect();
    let mut janela = open(torrents, Theme::Dark, JANELA, 1.0);
    let pedidos_de_detalhe = |janela: &mut Window| std::mem::take(&mut janela.state_mut().requests);
    pedidos_de_detalhe(&mut janela);
    janela.key_press(Key::ArrowDown);
    janela.run();
    assert_eq!(
        pedidos_de_detalhe(&mut janela),
        [Request::ShowDetails(Some(ids[0]))]
    );
    janela.key_press(Key::ArrowDown);
    janela.run();
    assert_eq!(
        pedidos_de_detalhe(&mut janela),
        [Request::ShowDetails(Some(ids[1]))]
    );
    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.run();
    assert_eq!(
        pedidos_de_detalhe(&mut janela),
        [Request::ShowDetails(None)]
    );
    assert!(tem(&janela, "2 torrents selecionados"));
}

#[test]
fn cada_estado_diz_o_que_acontece_e_oferece_o_que_da_para_fazer() {
    let todos = session();
    let casos = [
        (
            State::Downloading,
            false,
            "Baixando",
            vec!["Abrir pasta", "Verificar de novo", "Subir na fila"],
        ),
        (
            State::Seeding,
            false,
            "Semeando",
            vec!["Abrir pasta", "Verificar de novo"],
        ),
        (
            State::Queued,
            false,
            "Começa quando houver vaga",
            vec!["Para o topo da fila"],
        ),
        (
            State::Verifying,
            false,
            "Conferindo cada pedaço",
            vec!["Abrir pasta"],
        ),
        (
            State::Stopped,
            false,
            "Retomar continua",
            vec!["Verificar de novo"],
        ),
        (
            State::Completed,
            false,
            "Não está enviando",
            vec!["Abrir pasta"],
        ),
        (
            State::Failed,
            false,
            "a pasta de destino não existe mais",
            vec!["Tentar de novo"],
        ),
        (
            State::FetchingMetadata,
            false,
            "Pedindo a lista de arquivos",
            vec!["Cancelar busca"],
        ),
        (
            State::Stopped,
            true,
            "Falta escolher onde salvar",
            vec!["Escolher pasta e arquivos"],
        ),
    ];
    for (state, aguarda, frase, acoes) in casos {
        let torrent = todos
            .iter()
            .find(|torrent| {
                torrent.state == state && torrent.awaiting_choice == aguarda && torrent.peers > 0
            })
            .unwrap()
            .clone();
        conferir_detalhe(torrent, frase, &acoes);
    }
    let preso = todos
        .iter()
        .find(|torrent| torrent.peers == 0)
        .unwrap()
        .clone();
    conferir_detalhe(preso, "desça na fila ou pause", &["Descer na fila"]);
}

fn conferir_detalhe(torrent: seedpace_core::Summary, frase: &str, acoes: &[&str]) {
    let mut janela = open(vec![torrent.clone()], Theme::Dark, MINIMA, 1.0);
    janela.state_mut().details = Some((torrent.id, details(&torrent)));
    janela.key_press(Key::ArrowDown);
    janela.run();
    assert!(tem(&janela, frase), "{frase}");
    for acao in acoes {
        assert!(
            janela.query_by_label(acao).is_some(),
            "{frase}: falta {acao}"
        );
    }
    assert!(janela.query_by_role(Role::ProgressIndicator).is_some());
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new(), "{frase}");
}

#[test]
fn canal_grande_conta_os_pedacos_e_os_arquivos_mudam_pelo_teclado() {
    let torrent = torrent(1, "fotos-da-serra", State::Downloading);
    let id = torrent.id;
    let mut janela = open(vec![torrent.clone()], Theme::Dark, JANELA, 1.0);
    janela.state_mut().details = Some((id, details(&torrent)));
    janela.key_press(Key::ArrowDown);
    janela.run();
    let bar = janela.get_by_role(Role::ProgressIndicator);
    assert_eq!(
        bar.accesskit_node().label().as_deref(),
        Some("67 de 160 pedaços")
    );
    requests(&mut janela);
    janela.get_by_label("dia 2/").focus();
    janela.run();
    janela.key_press(Key::Space);
    janela.run();
    assert_eq!(
        requests(&mut janela),
        [Request::SelectFiles(id, vec![0, 1])]
    );
}

#[test]
fn escolher_pasta_e_arquivos_abre_o_dialogo_do_magnet_pendente() {
    let mut pendente = torrent(1, "cartilha", State::Stopped);
    pendente.awaiting_choice = true;
    pendente.dir = PathBuf::new();
    let id = pendente.id;
    let mut janela = open(vec![pendente], Theme::Dark, JANELA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.run();
    requests(&mut janela);
    janela.get_by_label("Escolher pasta e arquivos").click();
    janela.run();
    assert_eq!(
        requests(&mut janela),
        [Request::Preview(Source::Pending(id))]
    );
}

#[test]
fn a_pasta_da_pessoa_aparece_e_e_aceita_como_til() {
    let mut janela = open(vec![], Theme::Dark, JANELA, 1.0);
    let home = Path::new("casa").join("de").join("alguem");
    janela.state_mut().screen.home = Some(home.clone());
    janela.state_mut().snapshot.config.default_dir = home.join("Downloads");
    abrir_o_dialogo(&mut janela, vec![arquivo("fotos.torrent")]);
    responder_previa(&mut janela);
    let destination = Path::new("~").join("Downloads").join("fotos-da-serra");
    assert!(tem(&janela, &format!("Vai para {}", destination.display())));
    requests(&mut janela);
    janela.key_press(Key::Enter);
    janela.run();
    let esperada = AddOptions {
        dir: home.join("Downloads"),
        ..AddOptions::default()
    };
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, esperada)]
    );
}

/// Nove arquivos em `dir`, com nomes que dizem o número.
fn nove(dir: &str) -> Vec<PathBuf> {
    (1..=9)
        .map(|number| Path::new(dir).join(format!("meu-{number}.txt")))
        .collect()
}

/// Leva o foco por Tab até a área que rola e devolve se chegou.
fn tab_ate(janela: &mut Window, papel: Role) -> bool {
    for _ in 0..12 {
        let focado = janela.query_all_by_role(papel).any(|no| no.is_focused());
        if focado {
            return true;
        }
        janela.key_press(Key::Tab);
        janela.run();
    }
    false
}

/// Com o foco na lista de nove, cada tecla mostra o que promete e o foco não sai dela.
fn andar_pelos_nove(janela: &mut Window) {
    assert!(tem(janela, "meu-1.txt") && !tem(janela, "meu-9.txt"));
    for (tecla, a_vista, escondido) in [
        (Key::End, "meu-9.txt", "meu-1.txt"),
        (Key::Home, "meu-1.txt", "meu-9.txt"),
        (Key::PageDown, "meu-6.txt", "meu-1.txt"),
        (Key::PageUp, "meu-1.txt", "meu-6.txt"),
    ] {
        janela.key_press(tecla);
        janela.run();
        assert!(tem(janela, a_vista), "{tecla:?} não mostrou {a_vista}");
        assert!(!tem(janela, escondido), "{tecla:?} deixou {escondido}");
    }
    for number in 1..=9 {
        let name = format!("meu-{number}.txt");
        let mut setas = 0;
        while !tem(janela, &name) {
            setas += 1;
            assert!(setas < 9, "as setas não chegam a {name}");
            janela.key_press(Key::ArrowDown);
            janela.run();
        }
    }
    janela.key_press(Key::ArrowUp);
    janela.run();
    let mut areas = janela.query_all_by_role(Role::ScrollView);
    assert!(areas.any(|no| no.is_focused()), "o foco saiu da lista");
}

#[test]
fn remover_apagando_mostra_todos_os_nomes_so_pelo_teclado() {
    let torrents = vec![torrent(1, "album", State::Seeding)];
    let mut janela = open(torrents, Theme::Dark, MINIMA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press(Key::Delete);
    janela.run();
    assert!(tab_ate(&mut janela, Role::CheckBox));
    janela.key_press(Key::Space);
    janela.run();
    janela.state_mut().preexisting = Some(Preexisting {
        erased: nove("Downloads/album"),
        kept: vec![],
    });
    janela.run();

    assert!(tab_ate(&mut janela, Role::ScrollView));
    let name = "arquivos que já estavam na pasta também serão apagados";
    assert!(janela.get_by_label(name).is_focused());
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new());
    andar_pelos_nove(&mut janela);
}

#[test]
fn arquivos_existentes_do_adicionar_rolam_pelo_teclado() {
    let mut janela = open(vec![], Theme::Dark, MINIMA, 1.0);
    abrir_o_dialogo(&mut janela, vec![arquivo("fotos.torrent")]);
    responder_previa(&mut janela);
    janela.key_press(Key::Enter);
    janela.run();
    janela.state_mut().reply = Some(Err(Error::DestinationOccupied {
        existing: nove("Downloads/fotos-da-serra"),
    }));
    janela.run();
    janela.state_mut().reply = None;
    janela.run();
    assert!(tab_ate(&mut janela, Role::ScrollView));
    andar_pelos_nove(&mut janela);
}

#[test]
fn erro_comprido_rola_pelo_teclado_e_o_curto_nao_para_o_tab() {
    for (rows, rola) in [(1, false), (40, true)] {
        let mut janela = open(vec![], Theme::Dark, MINIMA, 1.0);
        abrir_o_dialogo(&mut janela, vec![arquivo("ruim.torrent")]);
        let reason = "motivo\n".repeat(rows);
        janela.state_mut().preview = Some(Err(Error::InvalidTorrent(reason)));
        janela.run();
        assert_eq!(tab_ate(&mut janela, Role::ScrollView), rola);
        if !rola {
            continue;
        }
        let topo = |janela: &Window| janela.get_by_label_contains("motivo").rect().top();
        let antes = topo(&janela);
        janela.key_press(Key::End);
        janela.run();
        assert!(topo(&janela) < antes, "End não rolou o erro");
    }
}

#[test]
fn avisos_compridos_rolam_pelo_teclado() {
    let mut janela = open(session(), Theme::Dark, MINIMA, 1.0);
    janela.state_mut().notices = (1..=60).map(|n| format!("aviso de número {n}")).collect();
    janela.run();
    janela.get_by_role(Role::Alert).click();
    janela.run();
    assert!(tab_ate(&mut janela, Role::ScrollView));
    let topo = |janela: &Window| janela.get_by_label("aviso de número 60").rect().top();
    let antes = topo(&janela);
    janela.key_press(Key::PageDown);
    janela.run();
    assert!(topo(&janela) < antes, "PageDown não rolou os avisos");
}

/// Nome de quem tem o foco depois de cada Tab.
fn caminho_do_tab(janela: &mut Window, quantos: usize) -> Vec<String> {
    let mut nomes = Vec::new();
    for _ in 0..quantos {
        janela.key_press(Key::Tab);
        janela.run();
        let focado = janela.query_all(egui_kittest::kittest::By::new());
        let mut focado = focado.filter(|no| no.is_focused());
        nomes.push(
            focado
                .next()
                .and_then(|no| no.accesskit_node().label())
                .unwrap_or_default(),
        );
    }
    nomes
}

#[test]
fn tab_segue_a_ordem_de_leitura_nos_grupos_a_direita() {
    let torrents = vec![torrent(1, "album", State::Downloading)];
    let mut janela = open(torrents, Theme::Dark, JANELA, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.run();
    let path = caminho_do_tab(&mut janela, 40);
    let assert_in_order = |nomes: &[&str]| {
        assert!(
            path.windows(nomes.len()).any(|trecho| trecho == nomes),
            "{nomes:?} fora de ordem em {path:?}"
        );
    };
    assert_in_order(&["Filtrar por nome", "Ajustes"]);
    assert_in_order(&[
        "Para o topo da fila",
        "Subir na fila",
        "Descer na fila",
        "Verificar de novo",
        "Abrir pasta",
    ]);

    janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    janela.run();
    let dir = janela.get_by_label("Pasta padrão");
    assert!(dir.is_focused(), "os ajustes não abrem no primeiro campo");
    let path = caminho_do_tab(&mut janela, 20);
    assert!(
        path.windows(2).any(|par| par == ["Cancelar", "Salvar"]),
        "{path:?}"
    );
}
