// No Windows, sem isto, a janela abre junto com um terminal.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod automation;
mod janela;
mod ponte;

use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use eframe::egui::ViewportBuilder;
use seedpace_core::{Error, Network};
use seedpace_engine::{Engine, default_state_dir};

use crate::{
    automation::{Automation, Recording, parse_script},
    janela::Window,
    ponte::Ponte,
};

/// Janela do Correnteza.
#[derive(Parser)]
#[command(name = "seedpace-app", version)]
struct Opcoes {
    /// Arquivos .torrent ou magnets para adicionar ao abrir
    #[arg(value_name = "TORRENT")]
    fontes: Vec<String>,
    /// Pasta onde o Correnteza guarda a lista de torrents
    #[arg(long, value_name = "DIR")]
    state: Option<PathBuf>,
    /// Usa só 127.0.0.1 nesta porta, sem DHT, LSD nem UPnP
    #[arg(long, value_name = "PORT")]
    local_only: Option<u16>,
    /// Desenha 60 quadros e sai
    #[arg(long, conflicts_with = "roteiro")]
    fumaca: bool,
    /// Grava uma imagem da própria janela e sai
    #[arg(long, value_name = "ARQUIVO.PNG", conflicts_with = "roteiro")]
    print: Option<PathBuf>,
    /// Opera a janela sozinho: passos como "tecla Delete; espera 1; foto a.png"
    #[arg(long, value_name = "PASSOS")]
    roteiro: Option<String>,
    /// Grava a própria janela, quadro a quadro, nesta pasta
    #[arg(long, value_name = "PASTA")]
    filme: Option<PathBuf>,
}

fn main() -> ExitCode {
    let Err(error) = rodar(Opcoes::parse()) else {
        return ExitCode::SUCCESS;
    };
    eprintln!("seedpace-app: {error}");
    match error {
        Error::StateInUse => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

fn rodar(opcoes: Opcoes) -> Result<(), Error> {
    let automation = montar_prova(&opcoes).map_err(Error::Engine)?;
    let unattended = automation.as_ref().is_some_and(Automation::unattended);
    let state = match opcoes.state {
        Some(state) => state,
        None => default_state_dir()?,
    };
    let runtime =
        tokio::runtime::Runtime::new().map_err(|error| Error::Engine(error.to_string()))?;
    let motor = runtime.block_on(Engine::open(
        &state,
        opcoes.local_only.map(Network::local_only),
    ));
    if matches!(motor, Err(Error::StateInUse)) && !unattended {
        // Quem abriu pelo ícone não vê o terminal.
        rfd::MessageDialog::new()
            .set_title("Correnteza")
            .set_description("O Correnteza já está aberto.")
            .show();
    }
    let mut ponte = Ponte::new(motor?, runtime.handle());
    let resultado_da_prova = automation.as_ref().map(Automation::outcome);

    let janela = ViewportBuilder::default()
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([960.0, 600.0])
        // Em prova, não tira o foco de quem está usando a máquina.
        .with_active(!unattended);
    let nativas = eframe::NativeOptions {
        viewport: janela,
        ..Default::default()
    };
    let (da_janela, fontes) = (&mut ponte, &opcoes.fontes);
    let janela = eframe::run_native(
        "Correnteza",
        nativas,
        Box::new(move |criacao| {
            Ok(Box::new(Window::new(
                &criacao.egui_ctx,
                da_janela,
                fontes,
                automation,
            )))
        }),
    );
    let fechado = runtime.block_on(ponte.fechar());
    janela.map_err(|error| Error::Engine(format!("a janela não abriu: {error}")))?;
    fechado?;
    resultado_da_prova.map_or(Ok(()), |outcome| outcome.check())
}

fn montar_prova(opcoes: &Opcoes) -> Result<Option<Automation>, String> {
    let fumaca = opcoes.fumaca.then(|| "quadros 60".to_owned());
    let foto = opcoes.print.as_ref().map(|arquivo| {
        // Dá tempo de a janela ter o tamanho final, as fontes prontas e o detalhe lido.
        format!("espera 1;foto {}", arquivo.display())
    });
    // `--fumaca` e `--print` juntos são um roteiro só.
    let passos: Vec<String> = [fumaca, foto].into_iter().flatten().collect();
    let prontos = (!passos.is_empty()).then(|| passos.join(";"));
    let roteiro = prontos.or_else(|| opcoes.roteiro.clone());
    let roteiro = roteiro.as_deref().map(parse_script).transpose()?;
    let filme = opcoes.filme.as_deref().map(Recording::new).transpose()?;
    Ok(Automation::new(roteiro, filme))
}
