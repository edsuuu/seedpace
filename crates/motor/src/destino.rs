//! Confere o destino antes de a librqbit abrir qualquer arquivo: ela corta e sobrescreve sem avisar.

use std::{
    collections::HashSet,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::SystemTime,
};

use correnteza_nucleo::{ArquivoPrevia, Erro};

/// Arquivo do torrent que já está no destino.
pub struct Existente {
    pub indice: usize,
    pub vazio: bool,
    caminho: PathBuf,
}

/// Vale para todos os arquivos do torrent, não só os escolhidos: a librqbit abre todos.
/// Devolve os que já existem. Quem chama decide se eles precisam de confirmação.
///
/// # Errors
/// `CaminhoRecusado` se um link simbólico leva para fora de `pasta` e `ArquivoMaior` se algum seria cortado.
pub fn conferir(
    pasta: &Path,
    destino: &Path,
    arquivos: &[ArquivoPrevia],
) -> Result<Vec<Existente>, Erro> {
    let mut existentes = Vec::new();
    for arquivo in arquivos {
        let caminho = destino.join(&arquivo.caminho);
        recusar_link_para_fora(pasta, &caminho)?;
        let dados = match std::fs::metadata(&caminho) {
            Ok(dados) => dados,
            Err(erro) if nao_existe(&erro) => continue,
            Err(erro) => return Err(Erro::Disco(format!("{}: {erro}", caminho.display()))),
        };
        if dados.len() > arquivo.tamanho && dados.is_file() {
            return Err(Erro::ArquivoMaior { caminho });
        }
        existentes.push(Existente {
            indice: arquivo.indice,
            vazio: dados.len() == 0,
            caminho,
        });
    }
    Ok(existentes)
}

/// # Errors
/// `DestinoOcupado` se sobrou algum arquivo que a pessoa não confirmou.
pub fn recusar_sem_confirmacao(existentes: Vec<Existente>) -> Result<(), Erro> {
    if existentes.is_empty() {
        return Ok(());
    }
    let existentes = existentes
        .into_iter()
        .map(|existente| existente.caminho)
        .collect();
    Err(Erro::DestinoOcupado { existentes })
}

/// O caminho com os links já resolvidos, até onde ele existe: um link não dá outro nome ao mesmo arquivo.
pub fn resolvido(caminho: &Path) -> PathBuf {
    caminho
        .ancestors()
        .find_map(|existente| {
            let real = existente.canonicalize().ok()?;
            let resto = caminho.strip_prefix(existente).ok()?;
            Some(real.components().chain(resto.components()).collect())
        })
        .unwrap_or_else(|| caminho.to_owned())
}

fn nao_existe(erro: &std::io::Error) -> bool {
    matches!(erro.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn recusar_link_para_fora(pasta: &Path, caminho: &Path) -> Result<(), Erro> {
    let trechos = caminho
        .ancestors()
        .take_while(|trecho| *trecho != pasta && trecho.starts_with(pasta));
    for trecho in trechos {
        if !trecho.is_symlink() {
            continue;
        }
        // Link quebrado também é recusado: abrir para escrita criaria o arquivo lá fora.
        let fica_dentro = trecho
            .canonicalize()
            .is_ok_and(|real| real.starts_with(pasta));
        if !fica_dentro {
            return Err(Erro::CaminhoRecusado {
                nome: trecho.display().to_string(),
                motivo: "é um link simbólico que sai da pasta escolhida".to_owned(),
            });
        }
    }
    Ok(())
}

/// Apaga os arquivos dados e as pastas do torrent que ficarem vazias. Devolve o que não saiu, com o motivo.
/// `solto` é o torrent de um arquivo só: o destino dele é a pasta da pessoa e nunca é apagado.
pub fn apagar<'a>(
    pasta: &Path,
    destino: &Path,
    arquivos: impl Iterator<Item = &'a ArquivoPrevia>,
    solto: bool,
) -> Vec<(PathBuf, String)> {
    let mut restaram = Vec::new();
    let mut pastas = HashSet::new();
    for arquivo in arquivos {
        let caminho = destino.join(&arquivo.caminho);
        // A pasta pode ter virado um link depois que o torrent entrou na lista.
        let apagado = recusar_link_para_fora(pasta, &caminho).and_then(|()| {
            // Arquivo que cresceu não é o que foi baixado: alguém o trocou ou editou.
            if std::fs::metadata(&caminho)
                .is_ok_and(|dados| dados.is_file() && dados.len() > arquivo.tamanho)
            {
                let motivo = "é maior que o arquivo do torrent; não é o que foi baixado";
                return Err(Erro::Disco(motivo.to_owned()));
            }
            match std::fs::remove_file(&caminho) {
                Err(erro) if !nao_existe(&erro) => Err(Erro::Disco(erro.to_string())),
                _ => Ok(()),
            }
        });
        match apagado {
            Ok(()) => pastas.extend(arquivo.caminho.ancestors().skip(1)),
            Err(Erro::Disco(motivo) | Erro::CaminhoRecusado { motivo, .. }) => {
                restaram.push((caminho, motivo));
            }
            Err(erro) => restaram.push((caminho, erro.to_string())),
        }
    }
    let mut pastas: Vec<_> = pastas
        .into_iter()
        .filter(|relativa| !solto || !relativa.as_os_str().is_empty())
        .collect();
    pastas.sort_by_key(|relativa| std::cmp::Reverse(relativa.components().count()));
    for relativa in pastas {
        // `remove_dir` recusa pasta com conteúdo: o que é da pessoa fica.
        std::fs::remove_dir(destino.join(relativa)).ok();
    }
    restaram
}

/// Espera o disco confirmar os arquivos escritos desde `inicio`. A librqbit só faz isso com o mapa de pedaços.
///
/// # Errors
/// No primeiro arquivo que o disco não confirmou, inclusive o que sumiu: a librqbit cria todos.
pub fn sincronizar(caminhos: &[PathBuf], inicio: SystemTime) -> std::io::Result<()> {
    for caminho in caminhos {
        if std::fs::metadata(caminho)?.modified()? >= inicio {
            // O Windows só confirma arquivo aberto para escrita.
            std::fs::OpenOptions::new()
                .write(true)
                .open(caminho)?
                .sync_all()?;
        }
    }
    Ok(())
}

/// Caminho absoluto e sem links da pasta escolhida.
///
/// # Errors
/// `Disco` se ela não existe, não é pasta ou não dá para escrever em UTF-8, que é como a librqbit a recebe.
pub fn pasta_escolhida(pasta: &Path) -> Result<PathBuf, Erro> {
    let falha = |motivo: String| Erro::Disco(format!("{}: {motivo}", pasta.display()));
    let real = pasta
        .canonicalize()
        .map_err(|erro| falha(erro.to_string()))?;
    if !real.is_dir() {
        return Err(falha("não é uma pasta".to_owned()));
    }
    if real.to_str().is_none() {
        return Err(falha("não é um caminho em UTF-8".to_owned()));
    }
    Ok(real)
}
