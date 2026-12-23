//! Roda o binário `correnteza` de verdade, com prazo e sem deixar processo para trás.
#![allow(dead_code, reason = "cada teste usa uma parte")]
#![allow(clippy::unwrap_used, reason = "código de teste")]

use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use correnteza_nucleo::{Estado, Resumo, Retrato};

use crate::apoio::{PORTA_CLIENTE, PRAZO};

/// Encerra o processo mesmo se o teste falhar no meio.
struct Processo(Child);

impl Drop for Processo {
    fn drop(&mut self) {
        // `kill` é SIGKILL; num processo que já saiu, os dois só devolvem erro.
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

impl Processo {
    fn esperar(&mut self, o_que: &str) -> ExitStatus {
        let comeco = Instant::now();
        loop {
            if let Some(saida) = self.0.try_wait().unwrap() {
                return saida;
            }
            assert!(comeco.elapsed() < PRAZO, "{o_que} não terminou");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn comando(estado: &Path, argumentos: &[&str]) -> Command {
    let mut comando = Command::new(env!("CARGO_BIN_EXE_correnteza"));
    comando
        .arg("--estado")
        .arg(estado)
        .args(["--so-local", &PORTA_CLIENTE.to_string()])
        .args(argumentos)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    comando
}

/// Roda até o fim. A saída só é lida depois: serve para comando que escreve pouco.
pub fn correnteza(estado: &Path, argumentos: &[&str]) -> Output {
    let mut processo = Processo(comando(estado, argumentos).spawn().unwrap());
    let status = processo.esperar(&format!("correnteza {argumentos:?}"));
    let ler = |fluxo: Option<&mut dyn std::io::Read>| {
        let mut bytes = Vec::new();
        fluxo.unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    };
    Output {
        status,
        stdout: ler(processo.0.stdout.as_mut().map(|fluxo| fluxo as _)),
        stderr: ler(processo.0.stderr.as_mut().map(|fluxo| fluxo as _)),
    }
}

pub fn certo(estado: &Path, argumentos: &[&str]) -> String {
    let saida = correnteza(estado, argumentos);
    assert!(saida.status.success(), "{argumentos:?}: {saida:?}");
    String::from_utf8(saida.stdout).unwrap()
}

/// Sai com 1 e devolve o que foi dito no erro.
pub fn recusado(estado: &Path, argumentos: &[&str]) -> String {
    let saida = correnteza(estado, argumentos);
    assert_eq!(saida.status.code(), Some(1), "{argumentos:?}: {saida:?}");
    String::from_utf8(saida.stderr).unwrap()
}

/// Um `correnteza --json` que continua rodando.
pub struct Aberto {
    processo: Processo,
    linhas: mpsc::Receiver<String>,
}

impl Aberto {
    pub fn iniciar(estado: &Path, argumentos: &[&str]) -> Self {
        let mut comando = comando(estado, argumentos);
        comando.arg("--json").stderr(Stdio::inherit());
        let mut processo = Processo(comando.spawn().unwrap());
        let saida = processo.0.stdout.take().unwrap();
        let (aviso, linhas) = mpsc::channel();
        std::thread::spawn(move || {
            for linha in BufReader::new(saida).lines().map_while(Result::ok) {
                if aviso.send(linha).is_err() {
                    return;
                }
            }
        });
        Self { processo, linhas }
    }

    pub fn pid(&self) -> u32 {
        self.processo.0.id()
    }

    pub fn proximo(&self) -> Retrato {
        let linha = self.linhas.recv_timeout(PRAZO).unwrap();
        serde_json::from_str(&linha).unwrap_or_else(|erro| panic!("{erro}: {linha}"))
    }

    /// Lê retratos até o único torrent cumprir a condição.
    pub fn esperar(&self, o_que: &str, condicao: impl Fn(&Resumo) -> bool) -> Resumo {
        let comeco = Instant::now();
        loop {
            let retrato = self.proximo();
            if let Some(torrent) = retrato.torrents.into_iter().find(|t| condicao(t)) {
                return torrent;
            }
            assert!(comeco.elapsed() < PRAZO, "não chegou a {o_que}");
        }
    }

    pub fn esperar_estado(&self, estado: Estado) -> Resumo {
        self.esperar(&estado.to_string(), |torrent| torrent.estado == estado)
    }

    /// `kill -9`: o processo não tem como gravar nada.
    pub fn matar(mut self) {
        self.processo.0.kill().unwrap();
        self.processo.0.wait().unwrap();
    }

    /// Ctrl-C: fecha direito e sai com 0.
    pub fn interromper(mut self) {
        let pid = self.processo.0.id().to_string();
        let sinal = Command::new("kill").args(["-INT", &pid]).status().unwrap();
        assert!(sinal.success());
        assert!(self.processo.esperar("depois do Ctrl-C").success());
    }
}

pub fn texto(caminho: &Path) -> &str {
    caminho.to_str().unwrap()
}
