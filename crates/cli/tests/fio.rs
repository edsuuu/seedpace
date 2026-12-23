//! O fio inteiro pelo binário: criar o `.torrent`, baixar de um semeador local e comparar os arquivos.
#![allow(clippy::unwrap_used, reason = "código de teste")]

#[path = "../../motor/tests/apoio/mod.rs"]
mod apoio;

use std::{
    path::Path,
    process::{Child, Command, Output, Stdio},
    time::Instant,
};

use apoio::*;

/// Encerra o processo mesmo se o teste falhar no meio.
struct Processo(Option<Child>);

impl Drop for Processo {
    fn drop(&mut self) {
        if let Some(mut filho) = self.0.take() {
            filho.kill().ok();
            filho.wait().ok();
        }
    }
}

fn correnteza(estado: &Path, argumentos: &[&str]) -> Output {
    let filho = Command::new(env!("CARGO_BIN_EXE_correnteza"))
        .arg("--estado")
        .arg(estado)
        .args(["--so-local", &PORTA_CLIENTE.to_string()])
        .args(argumentos)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut processo = Processo(Some(filho));
    let comeco = Instant::now();
    while processo.0.as_mut().unwrap().try_wait().unwrap().is_none() {
        assert!(
            comeco.elapsed() < PRAZO,
            "correnteza {argumentos:?} não terminou"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    processo.0.take().unwrap().wait_with_output().unwrap()
}

fn texto(caminho: &Path) -> &str {
    caminho.to_str().unwrap()
}

#[test]
fn cria_baixa_e_os_arquivos_sao_iguais() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", 3 << 20);
        let (torrent, estado, destino) = (
            raiz.join("fotos.torrent"),
            raiz.join("estado"),
            raiz.join("destino"),
        );
        std::fs::create_dir(&destino).unwrap();

        let criar = [
            "criar",
            texto(&origem),
            "--tracker",
            &Tracker::url(),
            "-o",
            texto(&torrent),
        ];
        let saida = correnteza(&estado, &criar);
        assert!(saida.status.success(), "{saida:?}");
        let de_novo = correnteza(&estado, &criar);
        assert_eq!(
            de_novo.status.code(),
            Some(1),
            "não substitui o que já existe"
        );

        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let baixar = [
            "baixar",
            texto(&torrent),
            "--pasta",
            texto(&destino),
            "--sair-ao-concluir",
        ];
        let saida = correnteza(&estado, &baixar);

        assert!(saida.status.success(), "{saida:?}");
        assert!(
            String::from_utf8_lossy(&saida.stdout).contains("100%"),
            "{saida:?}"
        );
        assert_eq!(hashes(&destino.join("fotos-da-serra")), hashes(&origem));
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn so_baixa_os_arquivos_escolhidos() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let raiz = temporaria.path();
        let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", 1 << 20);
        let (torrent, destino) = (raiz.join("fotos.torrent"), raiz.join("destino"));
        std::fs::create_dir(&destino).unwrap();
        criar_torrent(&origem, &torrent).await;
        let semeador = semear(&raiz.join("semeador"), &torrent, &raiz.join("origem")).await;
        let previa = semeador
            .previa(correnteza_nucleo::Fonte::Arquivo(torrent.clone()))
            .await
            .unwrap();
        let escolhido = &previa.arquivos[1];

        let indice = escolhido.indice.to_string();
        let argumentos = [
            "baixar",
            texto(&torrent),
            "--pasta",
            texto(&destino),
            "--so",
            &indice,
            "--sair-ao-concluir",
        ];
        let saida = correnteza(&raiz.join("estado"), &argumentos);

        assert!(saida.status.success(), "{saida:?}");
        let baixados = hashes(&destino.join("fotos-da-serra"));
        let originais = hashes(&origem);
        for (caminho, hash) in &originais {
            let igual = baixados.contains(&(caminho.clone(), hash.clone()));
            assert_eq!(
                igual,
                *caminho == escolhido.caminho,
                "{}",
                caminho.display()
            );
        }
        semeador.fechar().await.unwrap();
    });
}

#[test]
fn erro_sai_com_1_e_uso_errado_com_2() {
    com_rede(|| async {
        let temporaria = pasta_temporaria();
        let estado = temporaria.path().join("estado");
        let sumido = temporaria.path().join("sumido.torrent");
        let saida = correnteza(&estado, &["baixar", texto(&sumido)]);
        assert_eq!(saida.status.code(), Some(1), "{saida:?}");
        assert!(
            String::from_utf8_lossy(&saida.stderr).contains("sumido.torrent"),
            "{saida:?}"
        );
        assert_eq!(correnteza(&estado, &["baixar"]).status.code(), Some(2));
        let magnet = format!("magnet:?xt=urn:btih:{}", "0f".repeat(20));
        let saida = correnteza(&estado, &["baixar", &magnet]);
        assert_eq!(saida.status.code(), Some(1), "{saida:?}");
        assert!(
            String::from_utf8_lossy(&saida.stderr).contains("não traz tracker"),
            "{saida:?}"
        );
    });
}
