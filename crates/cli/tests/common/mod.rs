//! Roda o binário `seedpace` de verdade, com prazo e sem deixar processo para trás.
#![allow(dead_code, reason = "cada teste usa uma parte")]
#![allow(clippy::unwrap_used, reason = "código de teste")]

use std::{
    io::{BufRead, BufReader},
    path::Path,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use seedpace_core::{Snapshot, State, Summary};

use crate::support::{CLIENT_PORT, DEADLINE};

/// Encerra o processo mesmo se o teste falhar no meio.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        // `kill` é SIGKILL; num processo que já saiu, os dois só devolvem erro.
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

impl Process {
    fn wait_for(&mut self, what: &str) -> ExitStatus {
        let start = Instant::now();
        loop {
            if let Some(output) = self.0.try_wait().unwrap() {
                return output;
            }
            assert!(start.elapsed() < DEADLINE, "{what} não terminou");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn command(state: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_seedpace"));
    command
        .arg("--state")
        .arg(state)
        .args(["--local-only", &CLIENT_PORT.to_string()])
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Roda até o fim. A saída só é lida depois: serve para comando que escreve pouco.
pub fn seedpace(state: &Path, arguments: &[&str]) -> Output {
    let mut process = Process(command(state, arguments).spawn().unwrap());
    let status = process.wait_for(&format!("seedpace {arguments:?}"));
    let read = |stream: Option<&mut dyn std::io::Read>| {
        let mut bytes = Vec::new();
        stream.unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    };
    Output {
        status,
        stdout: read(process.0.stdout.as_mut().map(|stream| stream as _)),
        stderr: read(process.0.stderr.as_mut().map(|stream| stream as _)),
    }
}

pub fn succeed(state: &Path, arguments: &[&str]) -> String {
    let output = seedpace(state, arguments);
    assert!(output.status.success(), "{arguments:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Sai com 1 e devolve o que foi dito no erro.
pub fn rejected(state: &Path, arguments: &[&str]) -> String {
    let output = seedpace(state, arguments);
    assert_eq!(output.status.code(), Some(1), "{arguments:?}: {output:?}");
    String::from_utf8(output.stderr).unwrap()
}

/// Um `seedpace --json` que continua rodando.
pub struct Running {
    process: Process,
    lines: mpsc::Receiver<String>,
}

impl Running {
    pub fn start(state: &Path, arguments: &[&str]) -> Self {
        let mut command = command(state, arguments);
        command.arg("--json").stderr(Stdio::inherit());
        let mut process = Process(command.spawn().unwrap());
        let output = process.0.stdout.take().unwrap();
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        Self { process, lines }
    }

    pub fn pid(&self) -> u32 {
        self.process.0.id()
    }

    pub fn next_snapshot(&self) -> Snapshot {
        let line = self.lines.recv_timeout(DEADLINE).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|error| panic!("{error}: {line}"))
    }

    /// Lê retratos até o único torrent cumprir a condição.
    pub fn wait_for(&self, what: &str, condition: impl Fn(&Summary) -> bool) -> Summary {
        let start = Instant::now();
        loop {
            let snapshot = self.next_snapshot();
            if let Some(torrent) = snapshot.torrents.into_iter().find(|t| condition(t)) {
                return torrent;
            }
            assert!(start.elapsed() < DEADLINE, "não chegou a {what}");
        }
    }

    pub fn wait_for_state(&self, state: State) -> Summary {
        self.wait_for(&state.to_string(), |torrent| torrent.state == state)
    }

    /// `kill -9`: o processo não tem como gravar nada.
    pub fn kill(mut self) {
        self.process.0.kill().unwrap();
        self.process.0.wait().unwrap();
    }

    /// Ctrl-C: fecha direito e sai com 0.
    pub fn interrupt(mut self) {
        let pid = self.process.0.id().to_string();
        let signal = Command::new("kill").args(["-INT", &pid]).status().unwrap();
        assert!(signal.success());
        assert!(self.process.wait_for("depois do Ctrl-C").success());
    }
}

pub fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}
