//! O motor em regime: fila, limites, ratio, mapa de pedaços e tracker hostil.
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]

mod apoio;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use apoio::*;
use correnteza_motor::Motor;
use correnteza_nucleo::{ArquivoDetalhe, Config, Erro, Estado, Fonte, Id, Rede};

/// Cria os torrents na lista, na ordem, e devolve o `.torrent` de cada um. A origem fica em `<raiz>/origem`.
async fn encher_a_lista(
    motor: &Motor,
    raiz: &Path,
    nomes: &[&str],
    bytes: usize,
) -> Vec<(Id, PathBuf)> {
    let destino = raiz.join("destino");
    std::fs::create_dir_all(&destino).unwrap();
    let mut lista = Vec::new();
    for nome in nomes {
        let origem = gerar_arquivos(&raiz.join("origem"), nome, bytes);
        let torrent = raiz.join(format!("{nome}.torrent"));
        criar_torrent(&origem, &torrent).await;
        let fonte = Fonte::Arquivo(torrent.clone());
        let id = motor.previa(fonte).await.unwrap().id;
        motor.adicionar(id, em(&destino)).await.unwrap();
        lista.push((id, torrent));
    }
    lista
}

async fn mudar(motor: &Motor, mudanca: impl FnOnce(&mut Config)) {
    let mut config = motor.retrato().config.clone();
    mudanca(&mut config);
    motor.configurar(config).await.unwrap();
}

/// Espera a lista inteira ficar com estes estados, na ordem da fila.
async fn esperar_fila(motor: &Motor, fila: &[(Id, Estado)]) {
    esperar(motor, fila[0].0, &format!("{fila:?}"), |retrato| {
        let agora = retrato
            .torrents
            .iter()
            .map(|torrent| (torrent.id, torrent.estado));
        agora.eq(fila.iter().copied())
    })
    .await;
}

/// Sem ninguém semeando, quem tem a vaga fica "baixando" até o teste mandar.
#[test]
fn fila_respeita_o_maximo_a_ordem_e_a_pausa_da_pessoa() {
    use Estado::{Baixando, NaFila, Parado, Semeando};
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let estado = raiz.join("estado");
        let motor = abrir(&estado).await;
        mudar(&motor, |config| config.max_baixando = 2).await;
        let nomes = ["um", "dois", "tres", "quatro"];
        let lista = encher_a_lista(&motor, raiz, &nomes, 100_000).await;
        let [um, dois, tres, quatro] = [0, 1, 2, 3].map(|posicao: usize| lista[posicao].0);
        let fila = [
            (um, Baixando),
            (dois, Baixando),
            (tres, NaFila),
            (quatro, NaFila),
        ];
        esperar_fila(&motor, &fila).await;

        motor.mover_na_fila(quatro, 0).await.unwrap();
        let fila = [
            (quatro, Baixando),
            (um, Baixando),
            (dois, NaFila),
            (tres, NaFila),
        ];
        esperar_fila(&motor, &fila).await;

        motor.pausar(quatro).await.unwrap();
        let fila = [
            (quatro, Parado),
            (um, Baixando),
            (dois, Baixando),
            (tres, NaFila),
        ];
        esperar_fila(&motor, &fila).await;

        // Um conclui e semeia fora das vagas; o próximo da ordem entra, e o pausado continua onde estava.
        let semeador = semear(&raiz.join("semeador"), &lista[0].1, &raiz.join("origem")).await;
        let fila = [
            (quatro, Parado),
            (um, Semeando),
            (dois, Baixando),
            (tres, Baixando),
        ];
        esperar_fila(&motor, &fila).await;

        motor.retomar(quatro).await.unwrap();
        let fila = [
            (quatro, Baixando),
            (um, Semeando),
            (dois, Baixando),
            (tres, NaFila),
        ];
        esperar_fila(&motor, &fila).await;

        mudar(&motor, |config| config.max_baixando = 3).await;
        let fila = fila.map(|(id, estado)| match estado {
            NaFila => (id, Baixando),
            _ => (id, estado),
        });
        esperar_fila(&motor, &fila).await;

        // Posição além do fim é o fim, e a ordem sobrevive a reabrir.
        motor.mover_na_fila(quatro, 99).await.unwrap();
        motor.fechar().await.unwrap();
        let motor = abrir(&estado).await;
        let fila = [
            (um, Semeando),
            (dois, Baixando),
            (tres, Baixando),
            (quatro, Baixando),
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
        let raiz = temporaria.path();
        let motor = abrir(&raiz.join("estado")).await;
        mudar(&motor, |config| config.max_baixando = 1).await;
        let lista = encher_a_lista(&motor, raiz, &["um", "dois"], 100_000).await;
        let [um, dois] = [0, 1].map(|posicao: usize| lista[posicao].0);
        esperar_fila(&motor, &[(um, Estado::Baixando), (dois, Estado::NaFila)]).await;
        motor.pausar(dois).await.unwrap();
        assert_eq!(resumo(&motor, dois).estado, Estado::Parado);

        motor.retomar(dois).await.unwrap();

        assert_eq!(resumo(&motor, dois).estado, Estado::NaFila);
        assert_eq!(resumo(&motor, um).estado, Estado::Baixando);
    });
}

const MIB: u64 = 1 << 20;

/// Bytes por segundo durante 4 s, depois de gastar a cota que se junta no primeiro segundo.
async fn medir(motor: &Motor, id: Id) -> u64 {
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (comeco, antes) = (Instant::now(), resumo(motor, id).baixado);
    tokio::time::sleep(Duration::from_secs(4)).await;
    let baixou = resumo(motor, id).baixado - antes;
    assert_eq!(resumo(motor, id).estado, Estado::Baixando);
    (baixou as f64 / comeco.elapsed().as_secs_f64()) as u64
}

#[test]
fn limites_mudam_com_o_download_rodando() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let motor = abrir(&raiz.join("estado")).await;
        mudar(&motor, |config| config.limite_descida = Some(MIB as u32)).await;
        let lista = encher_a_lista(&motor, raiz, &["distribuicao"], 20 << 20).await;
        let (id, torrent) = &lista[0];
        let semeador = semear(&raiz.join("semeador"), torrent, &raiz.join("origem")).await;
        esperar(&motor, *id, "baixar", |retrato| {
            let torrent = &retrato.torrents[0];
            torrent.estado == Estado::Baixando && torrent.baixado > 0
        })
        .await;
        let aceito = MIB / 2..MIB * 12 / 10;
        let descida = medir(&motor, *id).await;
        assert!(aceito.contains(&descida), "descida: {descida} B/s");

        mudar(&semeador, |config| config.limite_subida = Some(MIB as u32)).await;
        mudar(&motor, |config| config.limite_descida = None).await;
        let subida = medir(&motor, *id).await;
        assert!(aceito.contains(&subida), "subida: {subida} B/s");

        mudar(&semeador, |config| config.limite_subida = None).await;
        let falta = resumo(&motor, *id).tamanho - resumo(&motor, *id).baixado;
        let comeco = Instant::now();
        let mut retratos = motor.assinar();
        while resumo(&motor, *id).estado != Estado::Semeando {
            assert_eq!(
                resumo(&motor, *id).estado,
                Estado::Baixando,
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
        let raiz = cena.destino.parent().unwrap();
        let (id, total) = (cena.previa.id, cena.previa.total);
        let estado = raiz.join("semeador");
        let semeador = semear(&estado, &cena.torrent, &raiz.join("origem")).await;
        let enviou = |minimo: u64| {
            move |retrato: &correnteza_nucleo::Retrato| retrato.torrents[0].enviado >= minimo
        };
        cena.motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar(&semeador, id, "enviar tudo uma vez", enviou(total)).await;
        esperar_estado(&cena.motor, id, Estado::Semeando).await;
        cena.motor.fechar().await.unwrap();

        let mut antes = resumo(&semeador, id).enviado;
        for _ in 0..2 {
            semeador.pausar(id).await.unwrap();
            assert!(resumo(&semeador, id).enviado >= antes);
            semeador.retomar(id).await.unwrap();
            esperar_estado(&semeador, id, Estado::Semeando).await;
            assert!(resumo(&semeador, id).enviado >= antes);
            antes = resumo(&semeador, id).enviado;
        }

        // Quem baixa depois das pausas soma: o contador da librqbit sozinho pararia em 1 vez.
        let segundo = abrir(&raiz.join("segundo")).await;
        let previa = segundo.previa(Fonte::Arquivo(cena.torrent.clone())).await;
        let destino = raiz.join("segundo-destino");
        std::fs::create_dir(&destino).unwrap();
        let adicao = em(&destino);
        segundo.adicionar(previa.unwrap().id, adicao).await.unwrap();
        esperar(&semeador, id, "enviar tudo duas vezes", enviou(2 * total)).await;
        esperar_estado(&segundo, id, Estado::Semeando).await;
        segundo.fechar().await.unwrap();

        mudar(&semeador, |config| config.alvo_ratio = Some(1.0)).await;
        esperar_estado(&semeador, id, Estado::Concluido).await;
        let enviado = resumo(&semeador, id).enviado;
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(resumo(&semeador, id).estado, Estado::Concluido);
        }
        semeador.fechar().await.unwrap();

        let rede = Some(Rede::so_local(PORTA_SEMEADOR));
        let semeador = Motor::abrir(&estado, rede).await.unwrap();
        esperar_estado(&semeador, id, Estado::Concluido).await;
        assert_eq!(resumo(&semeador, id).enviado, enviado);

        // Subir o alvo devolve à semeadura; baixar de novo para outra vez.
        mudar(&semeador, |config| config.alvo_ratio = Some(50.0)).await;
        esperar_estado(&semeador, id, Estado::Semeando).await;
        mudar(&semeador, |config| config.alvo_ratio = Some(1.0)).await;
        esperar_estado(&semeador, id, Estado::Concluido).await;

        semeador.retomar(id).await.unwrap();
        esperar_estado(&semeador, id, Estado::Semeando).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(resumo(&semeador, id).estado, Estado::Semeando);
        assert_eq!(resumo(&semeador, id).enviado, enviado);
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn ajuste_ruim_e_recusado_e_o_bom_sobrevive_a_reabrir() {
    com_rede(|| async {
        let cena = cenario().await;
        let antes = cena.motor.retrato().config.clone();
        let ruins: [fn(&mut Config); 7] = [
            |config| config.max_baixando = 0,
            |config| config.limite_descida = Some(0),
            |config| config.limite_subida = Some(16_383),
            |config| config.alvo_ratio = Some(0.0),
            |config| config.alvo_ratio = Some(f32::NAN),
            |config| config.alvo_ratio = Some(f32::INFINITY),
            |config| config.pasta_padrao = "nao-existe".into(),
        ];
        for estragar in ruins {
            let mut config = antes.clone();
            estragar(&mut config);
            let erro = cena.motor.configurar(config.clone()).await;
            assert!(erro.is_err(), "{config:?}");
            assert_eq!(cena.motor.retrato().config, antes);
        }

        mudar(&cena.motor, |config| {
            config.max_baixando = 7;
            config.limite_descida = Some(16_384);
            config.alvo_ratio = Some(1.5);
        })
        .await;
        let ajustada = cena.motor.retrato().config.clone();
        assert_eq!(ajustada.max_baixando, 7, "o retrato mostra na hora");
        cena.motor.fechar().await.unwrap();

        // `--so-local` vale só naquela vez: salvar outro ajuste não pode desligar a DHT para sempre.
        let guardado = std::fs::read_to_string(cena.estado.join("correnteza.json")).unwrap();
        assert!(guardado.contains("\"dht\": true"), "{guardado}");
        let motor = abrir(&cena.estado).await;
        assert_eq!(motor.retrato().config, ajustada);

        // Trocada pela pessoa, a rede é gravada para a próxima abertura.
        mudar(&motor, |config| config.rede.porta = 4258).await;
        motor.fechar().await.unwrap();
        let guardado = std::fs::read_to_string(cena.estado.join("correnteza.json")).unwrap();
        assert!(guardado.contains("\"porta\": 4258"), "{guardado}");
    });
}

#[test]
fn canal_e_detalhe_mostram_o_que_falta_e_onde() {
    com_rede(|| async {
        let cena = cenario_de(1 << 20).await;
        let raiz = cena.destino.parent().unwrap();
        let (motor, id) = (&cena.motor, cena.previa.id);
        let (parte, _) = semear_parte(raiz, &cena.torrent, &cena.origem).await;
        let indice = |nome: &str| {
            let mut arquivos = cena.previa.arquivos.iter();
            let arquivo = arquivos.find(|arquivo| arquivo.caminho.ends_with(nome));
            arquivo.unwrap().indice
        };
        let mut adicao = em(&cena.destino);
        // A parte tem a cachoeira e não tem a trilha.
        adicao.arquivos = Some(vec![indice("cachoeira.raw"), indice("trilha.raw")]);
        motor.adicionar(id, adicao).await.unwrap();
        esperar(motor, id, "a cachoeira", |retrato| {
            let torrent = &retrato.torrents[0];
            torrent.estado == Estado::Baixando && torrent.baixado > MIB * 9 / 10
        })
        .await;
        parte.fechar().await.unwrap();

        let torrent = resumo(motor, id);
        assert_eq!(torrent.canal.len(), 48);
        assert!(torrent.canal.contains(&0) && torrent.canal.contains(&255));

        let detalhe = motor.detalhe(id).await.unwrap();
        assert_eq!(detalhe.tamanho_pedaco, PEDACO);
        let pedacos = cena.previa.total.div_ceil(u64::from(PEDACO));
        assert_eq!(u64::from(detalhe.total_pedacos), pedacos);
        assert_eq!(detalhe.pedacos.len() as u64, pedacos, "um por pedaço");
        assert_eq!(detalhe.trackers, 1);
        let do_arquivo = |nome: &str| -> &ArquivoDetalhe {
            let mut arquivos = detalhe.arquivos.iter();
            arquivos
                .find(|arquivo| arquivo.caminho.ends_with(nome))
                .unwrap()
        };
        let trilha = do_arquivo("trilha.raw");
        assert!(trilha.baixado < trilha.tamanho, "é o que falta na parte");
        let escolhidos = detalhe.arquivos.iter().filter(|arquivo| arquivo.escolhido);
        assert_eq!(escolhidos.count(), 2);

        // O magnet serve para outra pessoa: acha os metadados sozinho.
        let semeador = semear(&raiz.join("semeador"), &cena.torrent, &raiz.join("origem")).await;
        let (estado, rede) = (raiz.join("outro"), Some(Rede::so_local(4253)));
        let outro = Motor::abrir(&estado, rede).await.unwrap();
        let magnet = Fonte::Magnet(detalhe.magnet.clone());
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
        assert_eq!(desconhecido, Err(Erro::NaoEncontrado(id)));

        let magnet = format!("magnet:?xt=urn:btih:{id}&tr={}", Tracker::url());
        let adicao = em(&cena.destino);
        motor
            .adicionar_magnet(magnet.clone(), adicao)
            .await
            .unwrap();
        let detalhe = motor.detalhe(id).await.unwrap();
        assert!(detalhe.arquivos.is_empty() && detalhe.pedacos.is_empty());
        assert_eq!((detalhe.magnet, detalhe.trackers), (magnet, 1));
        motor.remover(id, false).await.unwrap();

        motor.previa(Fonte::Arquivo(cena.torrent)).await.unwrap();
        motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar_estado(motor, id, Estado::Baixando).await;
        std::fs::remove_dir_all(cena.destino.join("fotos-da-serra")).unwrap();
        assert!(motor.verificar(id).await.is_err());
        let detalhe = motor.detalhe(id).await.unwrap();
        assert_eq!(detalhe.arquivos.len(), 3);
        assert!(detalhe.pedacos.is_empty() && detalhe.total_pedacos > 0);
        assert!(resumo(motor, id).canal.is_empty());
    });
}

#[test]
fn tracker_hostil_e_cortado_e_o_torrent_conclui_pelo_bom() {
    com_rede(|| async {
        let hostil = TrackerHostil::iniciar();
        let cena = cenario().await;
        let raiz = cena.destino.parent().unwrap();
        let torrent = raiz.join("com-hostil.torrent");
        let trackers = vec![
            TrackerHostil::url("gigante"),
            TrackerHostil::url("sem-fim"),
            Tracker::url(),
        ];
        let bytes = correnteza_motor::criar(&cena.origem, trackers, Some(PEDACO))
            .await
            .unwrap();
        std::fs::write(&torrent, bytes).unwrap();
        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let id = cena.motor.previa(Fonte::Arquivo(torrent)).await.unwrap().id;
        cena.motor.adicionar(id, em(&cena.destino)).await.unwrap();
        esperar_estado(&cena.motor, id, Estado::Semeando).await;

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
