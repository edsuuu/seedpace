//! O motor em regime: fila, limites, ratio, mapa de pedaços e tracker hostil.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]

mod support;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use seedpace_core::{Config, Error, FileDetails, Id, Network, Source, State};
use seedpace_engine::Engine;
use support::*;

/// Cria os torrents na lista, na ordem, e devolve o `.torrent` de cada um. A origem fica em `<raiz>/origem`.
async fn encher_a_lista(
    motor: &Engine,
    root: &Path,
    nomes: &[&str],
    bytes: usize,
) -> Vec<(Id, PathBuf)> {
    let destination = root.join("destino");
    std::fs::create_dir_all(&destination).unwrap();
    let mut lista = Vec::new();
    for name in nomes {
        let origem = gerar_arquivos(&root.join("origem"), name, bytes);
        let torrent = root.join(format!("{name}.torrent"));
        criar_torrent(&origem, &torrent).await;
        let fonte = Source::File(torrent.clone());
        let id = motor.previa(fonte).await.unwrap().id;
        motor.adicionar(id, em(&destination)).await.unwrap();
        lista.push((id, torrent));
    }
    lista
}

async fn mudar(motor: &Engine, mudanca: impl FnOnce(&mut Config)) {
    let mut config = motor.retrato().config.clone();
    mudanca(&mut config);
    motor.configurar(config).await.unwrap();
}

/// Espera a lista inteira ficar com estes estados, na ordem da fila.
async fn esperar_fila(motor: &Engine, fila: &[(Id, State)]) {
    esperar(motor, fila[0].0, &format!("{fila:?}"), |retrato| {
        let agora = retrato
            .torrents
            .iter()
            .map(|torrent| (torrent.id, torrent.state));
        agora.eq(fila.iter().copied())
    })
    .await;
}

/// Sem ninguém semeando, quem tem a vaga fica "baixando" até o teste mandar.
#[test]
fn fila_respeita_o_maximo_a_ordem_e_a_pausa_da_pessoa() {
    use State::{Downloading, Queued, Seeding, Stopped};
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let state = root.join("estado");
        let motor = abrir(&state).await;
        mudar(&motor, |config| config.max_downloading = 2).await;
        let nomes = ["um", "dois", "tres", "quatro"];
        let lista = encher_a_lista(&motor, root, &nomes, 100_000).await;
        let [um, dois, tres, quatro] = [0, 1, 2, 3].map(|posicao: usize| lista[posicao].0);
        let fila = [
            (um, Downloading),
            (dois, Downloading),
            (tres, Queued),
            (quatro, Queued),
        ];
        esperar_fila(&motor, &fila).await;

        motor.mover_na_fila(quatro, 0).await.unwrap();
        let fila = [
            (quatro, Downloading),
            (um, Downloading),
            (dois, Queued),
            (tres, Queued),
        ];
        esperar_fila(&motor, &fila).await;

        motor.pausar(quatro).await.unwrap();
        let fila = [
            (quatro, Stopped),
            (um, Downloading),
            (dois, Downloading),
            (tres, Queued),
        ];
        esperar_fila(&motor, &fila).await;

        // Um conclui e semeia fora das vagas; o próximo da ordem entra, e o pausado continua onde estava.
        let semeador = semear(&root.join("semeador"), &lista[0].1, &root.join("origem")).await;
        let fila = [
            (quatro, Stopped),
            (um, Seeding),
            (dois, Downloading),
            (tres, Downloading),
        ];
        esperar_fila(&motor, &fila).await;

        motor.retomar(quatro).await.unwrap();
        let fila = [
            (quatro, Downloading),
            (um, Seeding),
            (dois, Downloading),
            (tres, Queued),
        ];
        esperar_fila(&motor, &fila).await;

        mudar(&motor, |config| config.max_downloading = 3).await;
        let fila = fila.map(|(id, state)| match state {
            Queued => (id, Downloading),
            _ => (id, state),
        });
        esperar_fila(&motor, &fila).await;

        // Posição além do fim é o fim, e a ordem sobrevive a reabrir.
        motor.mover_na_fila(quatro, 99).await.unwrap();
        motor.fechar().await.unwrap();
        let motor = abrir(&state).await;
        let fila = [
            (um, Seeding),
            (dois, Downloading),
            (tres, Downloading),
            (quatro, Downloading),
        ];
        esperar_fila(&motor, &fila).await;
        semeador.fechar().await.unwrap();
    });
}

/// Retomar quem não tem vaga não derruba quem está baixando nem começa por um instante.
#[test]
fn retomar_sem_vaga_espera_na_fila() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let motor = abrir(&root.join("estado")).await;
        mudar(&motor, |config| config.max_downloading = 1).await;
        let lista = encher_a_lista(&motor, root, &["um", "dois"], 100_000).await;
        let [um, dois] = [0, 1].map(|posicao: usize| lista[posicao].0);
        esperar_fila(&motor, &[(um, State::Downloading), (dois, State::Queued)]).await;
        motor.pausar(dois).await.unwrap();
        assert_eq!(resumo(&motor, dois).state, State::Stopped);

        motor.retomar(dois).await.unwrap();

        assert_eq!(resumo(&motor, dois).state, State::Queued);
        assert_eq!(resumo(&motor, um).state, State::Downloading);
    });
}

const MIB: u64 = 1 << 20;

/// Bytes por segundo durante 4 s, depois de gastar a cota que se junta no primeiro segundo.
async fn medir(motor: &Engine, id: Id) -> u64 {
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (comeco, antes) = (Instant::now(), resumo(motor, id).downloaded);
    tokio::time::sleep(Duration::from_secs(4)).await;
    let baixou = resumo(motor, id).downloaded - antes;
    assert_eq!(resumo(motor, id).state, State::Downloading);
    (baixou as f64 / comeco.elapsed().as_secs_f64()) as u64
}

#[test]
fn limites_mudam_com_o_download_rodando() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let root = temporaria.path();
        let motor = abrir(&root.join("estado")).await;
        mudar(&motor, |config| config.down_limit = Some(MIB as u32)).await;
        let lista = encher_a_lista(&motor, root, &["distribuicao"], 20 << 20).await;
        let (id, torrent) = &lista[0];
        let semeador = semear(&root.join("semeador"), torrent, &root.join("origem")).await;
        esperar(&motor, *id, "baixar", |retrato| {
            let torrent = &retrato.torrents[0];
            torrent.state == State::Downloading && torrent.downloaded > 0
        })
        .await;
        let aceito = MIB / 2..MIB * 12 / 10;
        let down_rate = medir(&motor, *id).await;
        assert!(aceito.contains(&down_rate), "descida: {down_rate} B/s");

        mudar(&semeador, |config| config.up_limit = Some(MIB as u32)).await;
        mudar(&motor, |config| config.down_limit = None).await;
        let up_rate = medir(&motor, *id).await;
        assert!(aceito.contains(&up_rate), "subida: {up_rate} B/s");

        mudar(&semeador, |config| config.up_limit = None).await;
        let falta = resumo(&motor, *id).size - resumo(&motor, *id).downloaded;
        let comeco = Instant::now();
        let mut retratos = motor.assinar();
        while resumo(&motor, *id).state != State::Seeding {
            assert_eq!(
                resumo(&motor, *id).state,
                State::Downloading,
                "não reiniciou"
            );
            assert!(comeco.elapsed() < PRAZO);
            retratos.changed().await.unwrap();
        }
        let no_limite = Duration::from_secs(falta / MIB);
        assert!(
            comeco.elapsed() < no_limite / 3,
            "{falta} B em {:?}",
            comeco.elapsed()
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn enviado_nao_zera_e_a_meta_de_ratio_continua_valendo() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let (id, total) = (cena.previa.id, cena.previa.total);
        let state = root.join("semeador");
        let semeador = semear(&state, &cena.torrent, &root.join("origem")).await;
        let enviou = |minimo: u64| {
            move |retrato: &seedpace_core::Snapshot| retrato.torrents[0].uploaded >= minimo
        };
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar(&semeador, id, "enviar tudo uma vez", enviou(total)).await;
        esperar_estado(&cena.motor, id, State::Seeding).await;
        cena.motor.fechar().await.unwrap();

        let mut antes = resumo(&semeador, id).uploaded;
        for _ in 0..2 {
            semeador.pausar(id).await.unwrap();
            assert!(resumo(&semeador, id).uploaded >= antes);
            semeador.retomar(id).await.unwrap();
            esperar_estado(&semeador, id, State::Seeding).await;
            assert!(resumo(&semeador, id).uploaded >= antes);
            antes = resumo(&semeador, id).uploaded;
        }

        // Quem baixa depois das pausas soma: o contador da librqbit sozinho pararia em 1 vez.
        let segundo = abrir(&root.join("segundo")).await;
        let previa = segundo.previa(Source::File(cena.torrent.clone())).await;
        let destination = root.join("segundo-destino");
        std::fs::create_dir(&destination).unwrap();
        let adicao = em(&destination);
        segundo.adicionar(previa.unwrap().id, adicao).await.unwrap();
        esperar(&semeador, id, "enviar tudo duas vezes", enviou(2 * total)).await;
        esperar_estado(&segundo, id, State::Seeding).await;
        segundo.fechar().await.unwrap();

        mudar(&semeador, |config| config.ratio_target = Some(1.0)).await;
        esperar_estado(&semeador, id, State::Completed).await;
        let uploaded = resumo(&semeador, id).uploaded;
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(resumo(&semeador, id).state, State::Completed);
        }
        semeador.fechar().await.unwrap();

        let network = Some(Network::local_only(PORTA_SEMEADOR));
        let semeador = Engine::abrir(&state, network).await.unwrap();
        esperar_estado(&semeador, id, State::Completed).await;
        assert_eq!(resumo(&semeador, id).uploaded, uploaded);

        // Subir o alvo devolve à semeadura; baixar de novo para outra vez.
        mudar(&semeador, |config| config.ratio_target = Some(50.0)).await;
        esperar_estado(&semeador, id, State::Seeding).await;
        mudar(&semeador, |config| config.ratio_target = Some(1.0)).await;
        esperar_estado(&semeador, id, State::Completed).await;

        semeador.retomar(id).await.unwrap();
        esperar_estado(&semeador, id, State::Seeding).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(resumo(&semeador, id).state, State::Seeding);
        assert_eq!(resumo(&semeador, id).uploaded, uploaded);
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn ajuste_ruim_e_recusado_e_o_bom_sobrevive_a_reabrir() {
    com_rede(|| async {
        let cena = cenario().await;
        let antes = cena.motor.retrato().config.clone();
        let ruins: [fn(&mut Config); 7] = [
            |config| config.max_downloading = 0,
            |config| config.down_limit = Some(0),
            |config| config.up_limit = Some(16_383),
            |config| config.ratio_target = Some(0.0),
            |config| config.ratio_target = Some(f32::NAN),
            |config| config.ratio_target = Some(f32::INFINITY),
            |config| config.default_dir = "nao-existe".into(),
        ];
        for estragar in ruins {
            let mut config = antes.clone();
            estragar(&mut config);
            let error = cena.motor.configurar(config.clone()).await;
            assert!(error.is_err(), "{config:?}");
            assert_eq!(cena.motor.retrato().config, antes);
        }

        mudar(&cena.motor, |config| {
            config.max_downloading = 7;
            config.down_limit = Some(16_384);
            config.ratio_target = Some(1.5);
        })
        .await;
        let ajustada = cena.motor.retrato().config.clone();
        assert_eq!(ajustada.max_downloading, 7, "o retrato mostra na hora");
        cena.motor.fechar().await.unwrap();

        // `--so-local` vale só naquela vez: salvar outro ajuste não pode desligar a DHT para sempre.
        let guardado = std::fs::read_to_string(cena.state.join("correnteza.json")).unwrap();
        assert!(guardado.contains("\"dht\": true"), "{guardado}");
        let motor = abrir(&cena.state).await;
        assert_eq!(motor.retrato().config, ajustada);

        // Trocada pela pessoa, a rede é gravada para a próxima abertura.
        mudar(&motor, |config| config.network.port = 4258).await;
        motor.fechar().await.unwrap();
        let guardado = std::fs::read_to_string(cena.state.join("correnteza.json")).unwrap();
        assert!(guardado.contains("\"port\": 4258"), "{guardado}");
    });
}

#[test]
fn canal_e_detalhe_mostram_o_que_falta_e_onde() {
    com_rede(|| async {
        let cena = cenario_de(1 << 20).await;
        let root = cena.destination.parent().unwrap();
        let (motor, id) = (&cena.motor, cena.previa.id);
        let (parte, _) = semear_parte(root, &cena.torrent, &cena.origem).await;
        let index = |name: &str| {
            let mut files = cena.previa.files.iter();
            let arquivo = files.find(|arquivo| arquivo.path.ends_with(name));
            arquivo.unwrap().index
        };
        let mut adicao = em(&cena.destination);
        // A parte tem a cachoeira e não tem a trilha.
        adicao.files = Some(vec![index("cachoeira.raw"), index("trilha.raw")]);
        motor.adicionar(id, adicao).await.unwrap();
        esperar(motor, id, "a cachoeira", |retrato| {
            let torrent = &retrato.torrents[0];
            torrent.state == State::Downloading && torrent.downloaded > MIB * 9 / 10
        })
        .await;
        parte.fechar().await.unwrap();

        let torrent = resumo(motor, id);
        assert_eq!(torrent.piece_bar.len(), 48);
        assert!(torrent.piece_bar.contains(&0) && torrent.piece_bar.contains(&255));

        let detalhe = motor.detalhe(id).await.unwrap();
        assert_eq!(detalhe.piece_size, PEDACO);
        let pieces = cena.previa.total.div_ceil(u64::from(PEDACO));
        assert_eq!(u64::from(detalhe.piece_count), pieces);
        assert_eq!(detalhe.pieces.len() as u64, pieces, "um por pedaço");
        assert_eq!(detalhe.trackers, 1);
        let do_arquivo = |name: &str| -> &FileDetails {
            let mut files = detalhe.files.iter();
            files.find(|arquivo| arquivo.path.ends_with(name)).unwrap()
        };
        let trilha = do_arquivo("trilha.raw");
        assert!(trilha.downloaded < trilha.size, "é o que falta na parte");
        let escolhidos = detalhe.files.iter().filter(|arquivo| arquivo.selected);
        assert_eq!(escolhidos.count(), 2);

        // O magnet serve para outra pessoa: acha os metadados sozinho.
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        let (state, network) = (root.join("outro"), Some(Network::local_only(4253)));
        let outro = Engine::abrir(&state, network).await.unwrap();
        let magnet = Source::Magnet(detalhe.magnet.clone());
        assert_eq!(outro.previa(magnet).await.unwrap(), cena.previa);
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn detalhe_existe_em_todo_estado() {
    com_rede(|| async {
        let cena = cenario().await;
        let (motor, id) = (&cena.motor, cena.previa.id);
        let desconhecido = motor.detalhe(id).await;
        assert_eq!(desconhecido, Err(Error::NotFound(id)));

        let magnet = format!("magnet:?xt=urn:btih:{id}&tr={}", Tracker::url());
        let adicao = em(&cena.destination);
        motor
            .adicionar_magnet(magnet.clone(), adicao)
            .await
            .unwrap();
        let detalhe = motor.detalhe(id).await.unwrap();
        assert!(detalhe.files.is_empty() && detalhe.pieces.is_empty());
        assert_eq!((detalhe.magnet, detalhe.trackers), (magnet, 1));
        motor.remover(id, false).await.unwrap();

        motor.previa(Source::File(cena.torrent)).await.unwrap();
        motor.adicionar(id, em(&cena.destination)).await.unwrap();
        esperar_estado(motor, id, State::Downloading).await;
        std::fs::remove_dir_all(cena.destination.join("fotos-da-serra")).unwrap();
        assert!(motor.verificar(id).await.is_err());
        let detalhe = motor.detalhe(id).await.unwrap();
        assert_eq!(detalhe.files.len(), 3);
        assert!(detalhe.pieces.is_empty() && detalhe.piece_count > 0);
        assert!(resumo(motor, id).piece_bar.is_empty());
    });
}

#[test]
fn tracker_hostil_e_cortado_e_o_torrent_conclui_pelo_bom() {
    com_rede(|| async {
        let hostil = TrackerHostil::iniciar();
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let torrent = root.join("com-hostil.torrent");
        let trackers = vec![
            TrackerHostil::url("gigante"),
            TrackerHostil::url("sem-fim"),
            Tracker::url(),
        ];
        let bytes = seedpace_engine::criar(&cena.origem, trackers, Some(PEDACO))
            .await
            .unwrap();
        std::fs::write(&torrent, bytes).unwrap();
        let semeador = semear(&root.join("semeador"), &torrent, &root.join("origem")).await;
        let id = cena.motor.previa(Source::File(torrent)).await.unwrap().id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;

        let (mut viu_gigante, mut viu_sem_fim) = (false, false);
        while !(viu_gigante && viu_sem_fim) {
            let ataque = hostil.ataques.recv_timeout(Duration::from_secs(45));
            let ataque = ataque.expect("o pedido ao tracker que nunca termina não foi cortado");
            if ataque.gigante {
                // O que passa de 1 MiB ficou nos buffers do sistema.
                assert!(ataque.enviados < 16 << 20, "{ataque:?}");
                viu_gigante = true;
            } else {
                assert!(ataque.durou > Duration::from_secs(25), "{ataque:?}");
                viu_sem_fim = true;
            }
        }
        semeador.fechar().await.unwrap();
    });
}
