//! Entrada hostil: `.torrent` feito para escrever fora da pasta, estourar a memória ou derrubar o processo.
#![allow(clippy::unwrap_used, reason = "código de teste")]

mod apoio;

use std::{path::Path, time::Duration};

use apoio::*;
use correnteza_nucleo::{Erro, Fonte};

fn texto(valor: &[u8]) -> Vec<u8> {
    let mut campo = format!("{}:", valor.len()).into_bytes();
    campo.extend(valor);
    campo
}

/// `.torrent` de um arquivo dentro de uma pasta, escrito à mão: a librqbit não cria um assim.
/// Com o mapa de pedaços certo, para só o caminho ter defeito.
fn torrent(nome: &str, partes: &[&str]) -> Vec<u8> {
    let partes: Vec<u8> = partes.iter().flat_map(|p| texto(p.as_bytes())).collect();
    let mut bytes = b"d4:infod5:filesld6:lengthi10e4:pathl".to_vec();
    bytes.extend(partes);
    bytes.extend(b"eee4:name");
    bytes.extend(texto(nome.as_bytes()));
    bytes.extend(b"12:piece lengthi16384e6:pieces20:hhhhhhhhhhhhhhhhhhhhee");
    bytes
}

/// Tudo que existe embaixo de `raiz`, inclusive pasta vazia e link.
fn arvore(raiz: &Path) -> Vec<std::path::PathBuf> {
    let mut achados = Vec::new();
    let mut pastas = vec![raiz.to_owned()];
    while let Some(pasta) = pastas.pop() {
        for entrada in std::fs::read_dir(pasta).unwrap() {
            let entrada = entrada.unwrap();
            if entrada.file_type().unwrap().is_dir() {
                pastas.push(entrada.path());
            }
            achados.push(entrada.path());
        }
    }
    achados.sort();
    achados
}

/// Escreve cada caso fora da área vigiada, tenta adicionar e confere que nada nasceu em `raiz`,
/// onde moram o destino e tudo o que um `..` alcançaria.
fn recusados(casos: impl FnOnce(&Path) -> Vec<(String, Vec<u8>)>) {
    com_rede(|| async {
        let cena = cenario().await;
        let raiz = pasta_temporaria();
        let destino = raiz.path().join("a/b/destino");
        std::fs::create_dir_all(&destino).unwrap();
        let antes = arvore(raiz.path());
        let arquivos = cena.destino.parent().unwrap();
        for (caso, bytes) in casos(raiz.path()) {
            let torrent = arquivos.join("hostil.torrent");
            std::fs::write(&torrent, bytes).unwrap();
            let resultado = cena.motor.previa(Fonte::Arquivo(torrent)).await;
            if let Ok(previa) = &resultado {
                let adicionado = cena.motor.adicionar(previa.id, em(&destino)).await;
                tokio::time::sleep(Duration::from_secs(1)).await;
                panic!("{caso}: a prévia passou; adicionar deu {adicionado:?}");
            }
            assert!(
                matches!(
                    resultado,
                    Err(Erro::CaminhoRecusado { .. } | Erro::TorrentInvalido(_))
                ),
                "{caso}: {resultado:?}"
            );
            assert_eq!(arvore(raiz.path()), antes, "{caso}: nasceu algo no disco");
        }
        assert!(cena.motor.retrato().torrents.is_empty());
    });
}

#[test]
fn toda_forma_de_caminho_perigoso_e_recusada_e_nada_nasce() {
    recusados(|raiz| {
        let absoluto = raiz.join("fora.txt").display().to_string();
        let longo = "a".repeat(256);
        let nomes: [(&str, &str, &[&str]); 16] = [
            ("nome ..", "..", &["a"]),
            ("nome .", ".", &["a"]),
            ("nome absoluto", &absoluto, &["a"]),
            ("nome com barra", "x/../../..", &["a"]),
            ("nome com contrabarra", "..\\..", &["a"]),
            ("..", "x", &["..", "..", "fora.txt"]),
            ("absoluto", "x", &[&absoluto]),
            ("barra inicial", "x", &["/", "fora.txt"]),
            ("barra dentro", "x", &["../../fora.txt"]),
            ("contrabarra", "x", &["..\\..\\fora.txt"]),
            ("vazio", "x", &["", "a"]),
            ("ponto", "x", &[".", "a"]),
            ("sem componente", "x", &[]),
            ("nulo", "x", &["a\0b"]),
            ("controle", "x", &["a\u{1b}[2Jb"]),
            ("256 bytes", "x", &[&longo]),
        ];
        nomes
            .iter()
            .map(|(caso, nome, partes)| ((*caso).to_owned(), torrent(nome, partes)))
            .collect()
    });
}

/// Cada corte de um `.torrent` bom, listas sem fim e lixo: recusa, nunca queda do processo.
#[test]
fn bencode_cortado_fundo_ou_lixo_e_recusado_sem_derrubar_o_processo() {
    recusados(|_| {
        let bom = torrent("fotos", &["a.txt"]);
        let cortes = (0..bom.len()).map(|fim| (format!("corte em {fim}"), bom[..fim].to_vec()));
        let fundo = |abre: &str, vezes: usize| {
            let mut bytes = b"d4:info".to_vec();
            bytes.extend(abre.repeat(vezes).bytes());
            bytes
        };
        cortes
            .chain([
                ("listas sem fim".to_owned(), fundo("l", 4 << 20)),
                ("dicionários sem fim".to_owned(), fundo("d1:a", 1 << 20)),
                (
                    "tamanho de texto gigante".to_owned(),
                    b"d4:info99999999999999999999:x".to_vec(),
                ),
                ("lixo".to_owned(), conteudo(7, 1 << 20)),
            ])
            .collect()
    });
}

#[test]
fn torrent_de_33_mib_e_recusado_mesmo_com_o_comeco_valido() {
    com_rede(|| async {
        let cena = cenario().await;
        let grande = cena.destino.parent().unwrap().join("grande.torrent");
        let mut bytes = std::fs::read(&cena.torrent).unwrap();
        bytes.resize(33 << 20, 0);
        std::fs::write(&grande, bytes).unwrap();
        let erro = cena.motor.previa(Fonte::Arquivo(grande)).await.unwrap_err();
        assert!(erro.to_string().contains("32 MiB"), "{erro}");
    });
}

/// Arquivo sem fim (um dispositivo ou um pipe) no lugar do `.torrent` não é lido.
#[cfg(unix)]
#[test]
fn dispositivo_no_lugar_do_torrent_e_recusado() {
    com_rede(|| async {
        let cena = cenario().await;
        let link = cena.destino.parent().unwrap().join("zero.torrent");
        std::os::unix::fs::symlink("/dev/zero", &link).unwrap();
        assert!(cena.motor.previa(Fonte::Arquivo(link)).await.is_err());
    });
}

/// As regras de nome do Windows não valem aqui: recusar seria quebrar torrent legítimo.
#[cfg(unix)]
#[test]
fn pasta_e_t_e_arquivo_com_dois_pontos_baixam() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = raiz.join("origem/E.T.");
        std::fs::create_dir_all(&origem).unwrap();
        for (n, nome) in ["a: b.txt", "CON", "fim.", "o que?.txt"].iter().enumerate() {
            std::fs::write(origem.join(nome), conteudo(n as u64 + 1, 50_000)).unwrap();
        }
        let torrent = raiz.join("et.torrent");
        criar_torrent(&origem, &torrent).await;
        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let (motor, destino) = (abrir(&raiz.join("estado")).await, raiz.join("destino"));
        std::fs::create_dir(&destino).unwrap();
        let id = motor.previa(Fonte::Arquivo(torrent)).await.unwrap().id;

        motor.adicionar(id, em(&destino)).await.unwrap();

        esperar_estado(&motor, id, correnteza_nucleo::Estado::Semeando).await;
        assert_eq!(hashes(&destino.join("E.T.")), hashes(&origem));
        semeador.fechar().await.unwrap();
    });
}

/// `interval 0` faria o app perguntar sem parar: gasta o processador daqui e a banda de quem o
/// tracker apontar.
#[test]
fn tracker_que_pede_pressa_nao_e_chamado_sem_parar() {
    com_rede(|| async {
        let hostil = TrackerHostil::iniciar();
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", 100_000);
        let bytes =
            correnteza_motor::criar(&origem, vec![TrackerHostil::url("pressa")], Some(PEDACO))
                .await
                .unwrap();
        let torrent = raiz.join("pressa.torrent");
        std::fs::write(&torrent, bytes).unwrap();
        let destino = raiz.join("destino");
        std::fs::create_dir(&destino).unwrap();
        let motor = abrir(&raiz.join("estado")).await;
        let id = motor.previa(Fonte::Arquivo(torrent)).await.unwrap().id;
        motor.adicionar(id, em(&destino)).await.unwrap();

        tokio::time::sleep(Duration::from_secs(5)).await;

        let pedidos = hostil.pedidos.load(std::sync::atomic::Ordering::Relaxed);
        assert!((2..=8).contains(&pedidos), "{pedidos} pedidos em 5 s");
    });
}
