// No Windows, sem isto, a janela abre junto com um terminal.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod janela;
mod prova;

use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use correnteza_motor::{Motor, pasta_estado_padrao};
use correnteza_nucleo::{Erro, Rede};
use eframe::egui::ViewportBuilder;

use crate::{janela::Janela, prova::Prova};

/// Janela do Correnteza.
#[derive(Parser)]
#[command(name = "correnteza-app", version)]
struct Opcoes {
    /// Pasta onde o Correnteza guarda a lista de torrents
    #[arg(long, value_name = "PASTA")]
    estado: Option<PathBuf>,
    /// Usa só 127.0.0.1 nesta porta, sem DHT, LSD nem UPnP
    #[arg(long, value_name = "PORTA")]
    so_local: Option<u16>,
    /// Desenha 60 quadros e sai
    #[arg(long)]
    fumaca: bool,
    /// Grava uma imagem da própria janela e sai
    #[arg(long, value_name = "ARQUIVO.PNG")]
    print: Option<PathBuf>,
}

fn main() -> ExitCode {
    let Err(erro) = rodar(Opcoes::parse()) else {
        return ExitCode::SUCCESS;
    };
    eprintln!("correnteza-app: {erro}");
    match erro {
        Erro::EstadoEmUso => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

fn rodar(opcoes: Opcoes) -> Result<(), Erro> {
    let estado = match opcoes.estado {
        Some(estado) => estado,
        None => pasta_estado_padrao()?,
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|erro| Erro::Motor(erro.to_string()))?;
    let motor = runtime.block_on(Motor::abrir(&estado, opcoes.so_local.map(Rede::so_local)))?;
    let prova = Prova::nova(opcoes.fumaca, opcoes.print);
    let resultado_da_prova = prova.as_ref().map(Prova::resultado);

    let janela = ViewportBuilder::default()
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([960.0, 600.0])
        // Em prova, não tira o foco de quem está usando a máquina.
        .with_active(prova.is_none());
    let nativas = eframe::NativeOptions {
        viewport: janela,
        ..Default::default()
    };
    let retratos = motor.assinar();
    let janela = eframe::run_native(
        "Correnteza",
        nativas,
        Box::new(|criacao| {
            Ok(Box::new(Janela::nova(
                &criacao.egui_ctx,
                &runtime,
                retratos,
                prova,
            )))
        }),
    );
    let fechado = runtime.block_on(motor.fechar());
    janela.map_err(|erro| Erro::Motor(format!("a janela não abriu: {erro}")))?;
    fechado?;
    resultado_da_prova.map_or(Ok(()), |resultado| resultado.conferir())
}
