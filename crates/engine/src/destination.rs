//! Confere o destino antes de a librqbit abrir qualquer arquivo: ela corta e sobrescreve sem avisar.

use std::{
    collections::HashSet,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::SystemTime,
};

use seedpace_core::{Error, PreviewFile};

/// Arquivo do torrent que já está no destino.
pub struct ExistingFile {
    pub index: usize,
    pub empty: bool,
    path: PathBuf,
}

/// Vale para todos os arquivos do torrent, não só os escolhidos: a librqbit abre todos.
/// Devolve os que já existem. Quem chama decide se eles precisam de confirmação.
///
/// # Errors
/// `PathRejected` se um link simbólico leva para fora de `dir` e `FileLarger` se algum seria cortado.
pub fn check(
    dir: &Path,
    destination: &Path,
    files: &[PreviewFile],
) -> Result<Vec<ExistingFile>, Error> {
    let mut existing = Vec::new();
    for file in files {
        let path = destination.join(&file.path);
        reject_link_outside(dir, &path)?;
        let file_metadata = match std::fs::metadata(&path) {
            Ok(file_metadata) => file_metadata,
            Err(error) if is_missing(&error) => continue,
            Err(error) => return Err(Error::Disk(format!("{}: {error}", path.display()))),
        };
        if file_metadata.len() > file.size && file_metadata.is_file() {
            return Err(Error::FileLarger { path });
        }
        existing.push(ExistingFile {
            index: file.index,
            empty: file_metadata.len() == 0,
            path,
        });
    }
    Ok(existing)
}

/// # Errors
/// `DestinationOccupied` se sobrou algum arquivo que a pessoa não confirmou.
pub fn reject_unconfirmed(existing: Vec<ExistingFile>) -> Result<(), Error> {
    if existing.is_empty() {
        return Ok(());
    }
    let existing = existing
        .into_iter()
        .map(|existing_file| existing_file.path)
        .collect();
    Err(Error::DestinationOccupied { existing })
}

/// Caminho absoluto e sem links, como a pessoa o escreveria. No Windows, `canonicalize` devolve
/// `\\?\C:\pasta`, que o Explorador não abre e que não se parece com o que ela escolheu.
///
/// # Errors
/// Se o caminho não existe ou não pode ser lido.
pub fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = path.canonicalize()?;
    // Alguns nomes só existem com o prefixo, como `CON` ou os que terminam em ponto: esses ficam com ele.
    let plain = without_verbatim_prefix(&real)
        .filter(|plain| plain.canonicalize().is_ok_and(|again| again == real));
    Ok(plain.unwrap_or(real))
}

#[cfg(windows)]
fn without_verbatim_prefix(path: &Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    let mut plain = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => {
            std::ffi::OsString::from(format!("{}:", char::from(letter)))
        }
        Prefix::VerbatimUNC(server, share) => {
            let mut plain = std::ffi::OsString::from(r"\\");
            plain.push(server);
            plain.push(r"\");
            plain.push(share);
            plain
        }
        _ => return None,
    };
    plain.push(components.as_path());
    Some(plain.into())
}

#[cfg(not(windows))]
fn without_verbatim_prefix(_path: &Path) -> Option<PathBuf> {
    None
}

/// O caminho com os links já resolvidos, até onde ele existe: um link não dá outro nome ao mesmo arquivo.
pub fn resolved(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|ancestor| {
            let real = real_path(ancestor).ok()?;
            let rest = path.strip_prefix(ancestor).ok()?;
            Some(real.components().chain(rest.components()).collect())
        })
        .unwrap_or_else(|| path.to_owned())
}

fn is_missing(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn reject_link_outside(dir: &Path, path: &Path) -> Result<(), Error> {
    let sections = path
        .ancestors()
        .take_while(|section| *section != dir && section.starts_with(dir));
    for section in sections {
        if !section.is_symlink() {
            continue;
        }
        // Link quebrado também é recusado: abrir para escrita criaria o arquivo lá fora.
        let stays_inside = real_path(section).is_ok_and(|real| real.starts_with(dir));
        if !stays_inside {
            return Err(Error::PathRejected {
                name: section.display().to_string(),
                reason: "é um link simbólico que sai da pasta escolhida".to_owned(),
            });
        }
    }
    Ok(())
}

/// Apaga os arquivos dados e as pastas do torrent que ficarem vazias. Devolve o que não saiu, com o motivo.
/// `single` é o torrent de um arquivo só: o destino dele é a pasta da pessoa e nunca é apagado.
pub fn delete<'a>(
    dir: &Path,
    destination: &Path,
    files: impl Iterator<Item = &'a PreviewFile>,
    single: bool,
) -> Vec<(PathBuf, String)> {
    let mut remaining = Vec::new();
    let mut dirs = HashSet::new();
    for file in files {
        let path = destination.join(&file.path);
        // A pasta pode ter virado um link depois que o torrent entrou na lista.
        let deleted = reject_link_outside(dir, &path).and_then(|()| {
            // Arquivo que cresceu não é o que foi baixado: alguém o trocou ou editou.
            if std::fs::metadata(&path).is_ok_and(|file_metadata| {
                file_metadata.is_file() && file_metadata.len() > file.size
            }) {
                let reason = "é maior que o arquivo do torrent; não é o que foi baixado";
                return Err(Error::Disk(reason.to_owned()));
            }
            match std::fs::remove_file(&path) {
                Err(error) if !is_missing(&error) => Err(Error::Disk(error.to_string())),
                _ => Ok(()),
            }
        });
        match deleted {
            Ok(()) => dirs.extend(file.path.ancestors().skip(1)),
            Err(Error::Disk(reason) | Error::PathRejected { reason, .. }) => {
                remaining.push((path, reason));
            }
            Err(error) => remaining.push((path, error.to_string())),
        }
    }
    let mut dirs: Vec<_> = dirs
        .into_iter()
        .filter(|relative| !single || !relative.as_os_str().is_empty())
        .collect();
    dirs.sort_by_key(|relative| std::cmp::Reverse(relative.components().count()));
    for relative in dirs {
        // `remove_dir` recusa pasta com conteúdo: o que é da pessoa fica.
        std::fs::remove_dir(destination.join(relative)).ok();
    }
    remaining
}

/// Espera o disco confirmar os arquivos escritos desde `start`. A librqbit só faz isso com o mapa de pedaços.
///
/// # Errors
/// No primeiro arquivo que o disco não confirmou, inclusive o que sumiu: a librqbit cria todos.
pub fn sync_files(paths: &[PathBuf], start: SystemTime) -> std::io::Result<()> {
    for path in paths {
        if std::fs::metadata(path)?.modified()? >= start {
            // O Windows só confirma arquivo aberto para escrita.
            std::fs::OpenOptions::new()
                .write(true)
                .open(path)?
                .sync_all()?;
        }
    }
    Ok(())
}

/// Caminho absoluto e sem links da pasta escolhida.
///
/// # Errors
/// `Disk` se ela não existe, não é pasta ou não dá para escrever em UTF-8, que é como a librqbit a recebe.
pub fn chosen_dir(dir: &Path) -> Result<PathBuf, Error> {
    let failure = |reason: String| Error::Disk(format!("{}: {reason}", dir.display()));
    let real = real_path(dir).map_err(|error| failure(error.to_string()))?;
    if !real.is_dir() {
        return Err(failure("não é uma pasta".to_owned()));
    }
    if real.to_str().is_none() {
        return Err(failure("não é um caminho em UTF-8".to_owned()));
    }
    Ok(real)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn verbatim_prefix_is_removed_only_from_disks_and_shares() {
        let cases = [
            (r"\\?\C:\fotos\dia 1", Some(r"C:\fotos\dia 1")),
            (r"\\?\C:\", Some(r"C:\")),
            (r"\\?\UNC\casa\fotos\dia 1", Some(r"\\casa\fotos\dia 1")),
            (r"\\?\Volume{0f0f}\fotos", None),
            (r"C:\fotos", None),
        ];
        for (path, expected) in cases {
            let plain = without_verbatim_prefix(Path::new(path));
            assert_eq!(plain.as_deref(), expected.map(Path::new), "{path}");
        }
    }
}
