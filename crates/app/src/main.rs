// No Windows, sem isto, a janela abre junto com um terminal.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod automation;
mod bridge;
mod janela;

use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use eframe::egui::ViewportBuilder;
use seedpace_core::{Error, Network};
use seedpace_engine::{Engine, default_state_dir};

use crate::{
    automation::{Automation, Recording, parse_script},
    bridge::Bridge,
    janela::Window,
};

/// Janela do Seedpace.
#[derive(Parser)]
#[command(name = "seedpace-app", version)]
struct Options {
    /// Arquivos .torrent ou magnets para adicionar ao abrir
    #[arg(value_name = "TORRENT")]
    sources: Vec<String>,
    /// Pasta onde o Seedpace guarda a lista de torrents
    #[arg(long, value_name = "DIR")]
    state: Option<PathBuf>,
    /// Usa só 127.0.0.1 nesta porta, sem DHT, LSD nem UPnP
    #[arg(long, value_name = "PORT")]
    local_only: Option<u16>,
    /// Desenha 60 quadros e sai
    #[arg(long, conflicts_with = "script")]
    smoke: bool,
    /// Grava uma imagem da própria janela e sai
    #[arg(long, value_name = "FILE.PNG", conflicts_with = "script")]
    print: Option<PathBuf>,
    /// Opera a janela sozinho: passos como "key Delete; wait 1; shot a.png"
    #[arg(long, value_name = "STEPS")]
    script: Option<String>,
    /// Grava a própria janela, quadro a quadro, nesta pasta
    #[arg(long, value_name = "DIR")]
    record: Option<PathBuf>,
}

fn main() -> ExitCode {
    let Err(error) = run(Options::parse()) else {
        return ExitCode::SUCCESS;
    };
    eprintln!("seedpace-app: {error}");
    match error {
        Error::StateInUse => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

fn run(options: Options) -> Result<(), Error> {
    let automation = build_automation(&options).map_err(Error::Engine)?;
    let unattended = automation.as_ref().is_some_and(Automation::unattended);
    let state = match options.state {
        Some(state) => state,
        None => default_state_dir()?,
    };
    let runtime =
        tokio::runtime::Runtime::new().map_err(|error| Error::Engine(error.to_string()))?;
    let engine = runtime.block_on(Engine::open(
        &state,
        options.local_only.map(Network::local_only),
    ));
    if matches!(engine, Err(Error::StateInUse)) && !unattended {
        // Quem abriu pelo ícone não vê o terminal.
        rfd::MessageDialog::new()
            .set_title("Seedpace")
            .set_description("O Seedpace já está aberto.")
            .show();
    }
    let mut bridge = Bridge::new(engine?, runtime.handle());
    let outcome = automation.as_ref().map(Automation::outcome);

    let janela = ViewportBuilder::default()
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([960.0, 600.0])
        // Em prova, não tira o foco de quem está usando a máquina.
        .with_active(!unattended);
    let native_options = eframe::NativeOptions {
        viewport: janela,
        ..Default::default()
    };
    let (window_bridge, sources) = (&mut bridge, &options.sources);
    let janela = eframe::run_native(
        "Seedpace",
        native_options,
        Box::new(move |creation| {
            Ok(Box::new(Window::new(
                &creation.egui_ctx,
                window_bridge,
                sources,
                automation,
            )))
        }),
    );
    let closed = runtime.block_on(bridge.close());
    janela.map_err(|error| Error::Engine(format!("a janela não abriu: {error}")))?;
    closed?;
    outcome.map_or(Ok(()), |outcome| outcome.check())
}

fn build_automation(options: &Options) -> Result<Option<Automation>, String> {
    let smoke = options.smoke.then(|| "frames 60".to_owned());
    let shot = options.print.as_ref().map(|file| {
        // Dá tempo de a janela ter o tamanho final, as fontes prontas e o detalhe lido.
        format!("wait 1;shot {}", file.display())
    });
    // `--smoke` e `--print` juntos são um roteiro só.
    let steps: Vec<String> = [smoke, shot].into_iter().flatten().collect();
    let preset = (!steps.is_empty()).then(|| steps.join(";"));
    let script = preset.or_else(|| options.script.clone());
    let script = script.as_deref().map(parse_script).transpose()?;
    let recording = options.record.as_deref().map(Recording::new).transpose()?;
    Ok(Automation::new(script, recording))
}
