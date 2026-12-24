//! Fechar, cair, perder a pasta e perder o estado: nenhum torrent some e nenhum arquivo fica estragado.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod support;

use std::path::{Path, PathBuf};

use seedpace_core::{Error, Source, State};
use support::*;

fn trocar_no_estado(state: &Path, de: &str, para: &str) {
    let path = state.join("correnteza.json");
    let texto = std::fs::read_to_string(&path).unwrap();
    assert!(texto.contains(de), "{de} não está em {texto}");
    std::fs::write(path, texto.replace(de, para)).unwrap();
}

fn sessao_limpa(state: &Path) -> bool {
    std::fs::read_to_string(state.join("correnteza.json"))
        .unwrap()
        .contains("\"sessao_aberta\": false")
}

/// Com 300 KB a conferência pode acabar antes de o teste olhar: aí o torrent já espera a vez de rodar.
fn conferindo(state: State) -> bool {
    matches!(state, State::Verifying | State::Queued)
}

fn mapa(cena: &Cenario) -> PathBuf {
    cena.state.join(format!("librqbit/{}.bitv", cena.previa.id))
}

#[test]
fn fechar_no_meio_e_reabrir_continua_de_onde_parou() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let id = cena.previa.id;
        let (parte, tem) = semear_parte(root, &cena.torrent, &cena.origem).await;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar(&cena.motor, id, "a parte", |retrato| {
            let torrent = &retrato.torrents[0];
            torrent.state == State::Downloading && torrent.downloaded == tem
        })
        .await;
        cena.motor.fechar().await.unwrap();
        parte.fechar().await.unwrap();

        let motor = abrir(&cena.state).await;
        esperar_estado(&motor, id, State::Downloading).await;
        assert_eq!(resumo(&motor, id).downloaded, tem);
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        esperar_estado(&motor, id, State::Seeding).await;
        assert_eq!(
            hashes(&cena.destination.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
        semeador.fechar().await.unwrap();
    });
}

/// A conferência completa troca o arquivo do mapa de pedaços; a retomada rápida usa o que está lá.
#[cfg(unix)]
#[test]
fn fechamento_normal_reabre_sem_conferir_tudo() {
    use std::os::unix::fs::MetadataExt;
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        copiar(&cena.origem, &cena.destination.join("fotos-da-serra"));
        let adicao = seedpace_core::AddOptions {
            use_existing: true,
            ..em(&cena.destination)
        };
        cena.motor.adicionar(id, adicao).await.unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        let (mapa, state) = (mapa(&cena), cena.state.clone());
        cena.motor.fechar().await.unwrap();
        let antes = std::fs::metadata(&mapa).unwrap().ino();

        let motor = abrir(&state).await;
        esperar_estado(&motor, id, State::Seeding).await;
        assert_eq!(std::fs::metadata(&mapa).unwrap().ino(), antes);
        drop(motor);
    });
}

/// A cópia com o motor aberto é o disco como uma queda deixaria, com um trecho que não chegou a ser gravado.
#[test]
fn queda_com_trecho_perdido_confere_tudo_e_baixa_de_novo() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let id = cena.previa.id;
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        let copia = root.join("copia");
        copiar(&cena.state, &copia.join("estado"));
        copiar(&cena.destination, &copia.join("destino"));
        cena.motor.fechar().await.unwrap();
        semeador.fechar().await.unwrap();

        let (state, destination) = (copia.join("estado"), copia.join("destino"));
        trocar_no_estado(
            &state,
            cena.destination.to_str().unwrap(),
            destination.to_str().unwrap(),
        );
        let estragado = destination.join("fotos-da-serra/trilha.raw");
        let mut bytes = std::fs::read(&estragado).unwrap();
        bytes[40_000..].fill(0);
        std::fs::write(&estragado, bytes).unwrap();

        let motor = abrir(&state).await;
        assert!(conferindo(resumo(&motor, id).state));
        esperar_estado(&motor, id, State::Downloading).await;
        let downloaded = resumo(&motor, id).downloaded;
        assert!(
            downloaded > 0 && downloaded < cena.previa.total,
            "{downloaded}"
        );
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        esperar_estado(&motor, id, State::Seeding).await;
        assert_eq!(
            hashes(&destination.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn verificar_acha_o_que_estragou_no_disco() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let id = cena.previa.id;
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        let estragado = cena.destination.join("fotos-da-serra/trilha.raw");
        std::fs::write(&estragado, vec![0; 90_000]).unwrap();

        cena.motor.verificar(id).await.unwrap();
        assert!(conferindo(resumo(&cena.motor, id).state));
        esperar_estado(&cena.motor, id, State::Seeding).await;
        assert_eq!(
            hashes(&cena.destination.join("fotos-da-serra")),
            hashes(&cena.origem)
        );
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn verificar_com_a_pasta_sumida_fica_com_erro_e_retomar_recupera() {
    com_rede(|| async {
        let cena = cenario().await;
        let root = cena.destination.parent().unwrap();
        let id = cena.previa.id;
        let semeador = semear(&root.join("semeador"), &cena.torrent, &root.join("origem")).await;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Seeding).await;
        semeador.fechar().await.unwrap();

        // O disco externo desligou, e depois só a pasta do torrent sumiu.
        let pasta_final = cena.destination.join("fotos-da-serra");
        for sumida in [&cena.destination, &pasta_final] {
            let guardada = root.join("guardada");
            std::fs::rename(sumida, &guardada).unwrap();
            let error = cena.motor.verificar(id).await.unwrap_err();
            assert!(matches!(error, Error::Disk(_)), "{error}");
            assert_eq!(resumo(&cena.motor, id).state, State::Failed);
            assert!(cena.motor.retomar(id).await.is_err());
            assert!(!sumida.exists(), "a pasta não é recriada vazia");
            std::fs::rename(&guardada, sumida).unwrap();
            cena.motor.retomar(id).await.unwrap();
            esperar_estado(&cena.motor, id, State::Seeding).await;
        }
        assert_eq!(hashes(&pasta_final), hashes(&cena.origem));
    });
}

/// Semeando o que já estava no destino. São 60 MB porque, com pouco, a amostra que a librqbit
/// confere pega quase tudo e esconde a falha.
async fn semeando_60_mb() -> Cenario {
    let cena = cenario_de(20_000_000).await;
    copiar(&cena.origem, &cena.destination.join("fotos-da-serra"));
    let adicao = confirmando(&cena.destination);
    cena.motor.adicionar(cena.previa.id, adicao).await.unwrap();
    esperar_estado(&cena.motor, cena.previa.id, State::Seeding).await;
    cena
}

/// Zera 100 KB no meio: o trecho que não chegou ao disco.
fn estragar(destination: &Path) {
    let estragado = destination.join("fotos-da-serra/trilha.raw");
    let mut bytes = std::fs::read(&estragado).unwrap();
    bytes[10_000_000..10_100_000].fill(0);
    std::fs::write(&estragado, bytes).unwrap();
}

/// Completo e fechado direito, abriu "com erro" sem a pasta, e ela voltou estragada.
async fn abriu_com_erro_e_a_pasta_voltou_estragada() -> Cenario {
    let mut cena = semeando_60_mb().await;
    cena.motor.fechar().await.unwrap();

    let guardada = cena.destination.with_file_name("guardada");
    std::fs::rename(&cena.destination, &guardada).unwrap();
    cena.motor = abrir(&cena.state).await;
    assert_eq!(resumo(&cena.motor, cena.previa.id).state, State::Failed);
    std::fs::rename(&guardada, &cena.destination).unwrap();
    estragar(&cena.destination);
    cena
}

async fn achou_o_estrago(cena: &Cenario) {
    let id = cena.previa.id;
    esperar(&cena.motor, id, "o fim da conferência", |retrato| {
        matches!(
            retrato.torrents[0].state,
            State::Seeding | State::Downloading
        )
    })
    .await;
    let conferido = resumo(&cena.motor, id);
    assert_eq!(conferido.state, State::Downloading);
    assert!(conferido.downloaded > 0 && conferido.downloaded < cena.previa.total);
}

#[test]
fn verificar_quem_abriu_com_erro_confere_cada_pedaco() {
    com_rede(|| async {
        let cena = abriu_com_erro_e_a_pasta_voltou_estragada().await;
        cena.motor.verificar(cena.previa.id).await.unwrap();
        achou_o_estrago(&cena).await;
    });
}

#[test]
fn retomar_quem_abriu_com_erro_confere_cada_pedaco() {
    com_rede(|| async {
        let cena = abriu_com_erro_e_a_pasta_voltou_estragada().await;
        cena.motor.retomar(cena.previa.id).await.unwrap();
        achou_o_estrago(&cena).await;
    });
}

#[test]
fn reabrir_depois_de_uma_abertura_com_erro_confere_cada_pedaco() {
    com_rede(|| async {
        let mut cena = abriu_com_erro_e_a_pasta_voltou_estragada().await;
        cena.motor.fechar().await.unwrap();
        cena.motor = abrir(&cena.state).await;
        achou_o_estrago(&cena).await;
    });
}

/// O disco externo saiu com o app aberto e só voltou depois de fechar.
#[test]
fn fechar_sem_a_pasta_confere_cada_pedaco_quando_ela_volta() {
    com_rede(|| async {
        let mut cena = semeando_60_mb().await;
        let guardada = cena.destination.with_file_name("guardada");
        std::fs::rename(&cena.destination, &guardada).unwrap();
        cena.motor.fechar().await.unwrap();
        // Só este torrent paga a conferência: a marca dos outros continua limpa.
        assert!(sessao_limpa(&cena.state));
        std::fs::rename(&guardada, &cena.destination).unwrap();
        estragar(&cena.destination);

        cena.motor = abrir(&cena.state).await;
        achou_o_estrago(&cena).await;
    });
}

#[cfg(unix)]
#[test]
fn fechar_sem_a_pasta_e_sem_poder_apagar_o_mapa_deixa_a_marca_ligada() {
    use std::os::unix::fs::PermissionsExt;
    com_rede(|| async {
        let cena = semeando_60_mb().await;
        let permitir = |modo| {
            let permissoes = std::fs::Permissions::from_mode(modo);
            std::fs::set_permissions(cena.state.join("librqbit"), permissoes).unwrap();
        };
        std::fs::rename(
            &cena.destination,
            cena.destination.with_file_name("guardada"),
        )
        .unwrap();
        permitir(0o555);
        let fechado = cena.motor.fechar().await;
        permitir(0o755);
        fechado.unwrap();
        assert!(!sessao_limpa(&cena.state));
    });
}

#[test]
fn remover_quem_abriu_com_erro_nao_deixa_rastro_e_adicionar_de_novo_confere_tudo() {
    com_rede(|| async {
        let cena = abriu_com_erro_e_a_pasta_voltou_estragada().await;
        let id = cena.previa.id;
        cena.motor.remover(id, false).await.unwrap();
        // O `.torrent` pode trazer a chave pessoal do tracker.
        for sobra in ["librqbit", "torrents"] {
            let sobrou = hashes(&cena.state.join(sobra))
                .into_iter()
                .any(|(name, _)| name.to_string_lossy().contains(&id.to_string()));
            assert!(!sobrou, "sobrou arquivo do torrent em {sobra}");
        }

        let torrent = Source::File(cena.torrent.clone());
        cena.motor.previa(torrent).await.unwrap();
        let adicao = confirmando(&cena.destination);
        cena.motor.adicionar(id, adicao).await.unwrap();
        achou_o_estrago(&cena).await;
    });
}

#[test]
fn reabrir_com_a_pasta_sumida_nao_perde_o_torrent_nem_recria_a_pasta() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
        cena.motor.fechar().await.unwrap();
        let guardada = cena.destination.with_file_name("guardada");
        std::fs::rename(&cena.destination, &guardada).unwrap();

        let motor = abrir(&cena.state).await;
        assert_eq!(resumo(&motor, id).state, State::Failed);
        let error = motor.remover(id, true).await;
        assert!(matches!(error, Err(Error::NotDeleted { .. })), "{error:?}");
        assert!(!cena.destination.exists());
        assert_eq!(hashes(&guardada).len(), 3);
    });
}

/// Arquivo que cresceu com o app fechado passou a ser da pessoa: a librqbit o cortaria ao reabrir,
/// e "remover apagando" não pode levar o que o motor recusou.
#[test]
fn arquivo_que_cresceu_com_o_app_fechado_nao_e_cortado_nem_apagado() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
        cena.motor.fechar().await.unwrap();
        let pasta_final = cena.destination.join("fotos-da-serra");
        let crescido = pasta_final.join("trilha.raw");
        std::fs::write(&crescido, vec![7; 300_000]).unwrap();
        let antes = sha256(&crescido);

        let motor = abrir(&cena.state).await;
        assert_eq!(resumo(&motor, id).state, State::Failed);
        assert_eq!(sha256(&crescido), antes);

        let error = motor.remover(id, true).await.unwrap_err();
        let Error::NotDeleted { remaining } = error else {
            panic!("{error}")
        };
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].0, crescido);
        assert!(remaining[0].1.contains("maior"), "{}", remaining[0].1);
        assert_eq!(
            hashes(&pasta_final),
            [(PathBuf::from("trilha.raw"), antes)],
            "o resto era do torrent"
        );
        assert!(motor.retrato().torrents.is_empty());
    });
}

#[test]
fn queda_entre_esquecer_e_adicionar_volta_a_adicionar() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
        cena.motor.fechar().await.unwrap();
        // No nosso estado, ausente na librqbit, com a marca ligada.
        std::fs::remove_dir_all(cena.state.join("librqbit")).unwrap();
        trocar_no_estado(
            &cena.state,
            "\"sessao_aberta\": false",
            "\"sessao_aberta\": true",
        );

        let motor = abrir(&cena.state).await;
        esperar_estado(&motor, id, State::Downloading).await;
        assert_eq!(motor.retrato().torrents.len(), 1);
    });
}

#[test]
fn estado_ilegivel_usa_a_reserva_e_sem_ela_adota_da_librqbit_parado() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
        cena.motor.fechar().await.unwrap();
        let (principal, reserva) = (
            cena.state.join("correnteza.json"),
            cena.state.join("correnteza.json.bak"),
        );

        std::fs::write(&principal, "{").unwrap();
        let motor = abrir(&cena.state).await;
        esperar_estado(&motor, id, State::Downloading).await;
        motor.fechar().await.unwrap();
        let separado = cena.state.join("correnteza.json.corrompido");
        assert_eq!(std::fs::read(separado).unwrap(), b"{");

        std::fs::write(&principal, "{").unwrap();
        std::fs::write(&reserva, "").unwrap();
        let motor = abrir(&cena.state).await;
        esperar_estado(&motor, id, State::Stopped).await;
        let adotado = resumo(&motor, id);
        assert_eq!(adotado.dir, cena.destination.join("fotos-da-serra"));
        motor.retomar(id).await.unwrap();
        esperar_estado(&motor, id, State::Downloading).await;
    });
}

#[test]
fn copia_do_torrent_perdida_e_refeita_ou_pedida_de_novo() {
    com_rede(|| async {
        let cena = cenario().await;
        let id = cena.previa.id;
        cena.motor
            .adicionar(id, em(&cena.destination))
            .await
            .unwrap();
        esperar_estado(&cena.motor, id, State::Downloading).await;
        cena.motor.fechar().await.unwrap();
        let nossa = cena.state.join(format!("torrents/{id}.torrent"));
        let dela = cena.state.join(format!("librqbit/{id}.torrent"));

        std::fs::remove_file(&nossa).unwrap();
        let motor = abrir(&cena.state).await;
        esperar_estado(&motor, id, State::Downloading).await;
        assert!(nossa.exists());
        motor.fechar().await.unwrap();

        std::fs::remove_file(&nossa).unwrap();
        std::fs::remove_file(&dela).unwrap();
        let motor = abrir(&cena.state).await;
        let perdido = resumo(&motor, id);
        assert_eq!(
            (perdido.state, perdido.name.as_str()),
            (State::Failed, "fotos-da-serra")
        );
        motor.previa(Source::File(cena.torrent)).await.unwrap();
        motor.adicionar(id, em(&cena.destination)).await.unwrap();
        esperar_estado(&motor, id, State::Downloading).await;
        assert_eq!(motor.retrato().torrents.len(), 1);
    });
}

#[cfg(unix)]
#[test]
fn so_a_pessoa_le_a_pasta_de_estado() {
    use std::os::unix::fs::PermissionsExt;
    com_rede(|| async {
        let cena = cenario().await;
        let modo = std::fs::metadata(&cena.state).unwrap().permissions().mode();
        assert_eq!(modo & 0o777, 0o700);
    });
}
