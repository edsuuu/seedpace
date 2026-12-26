//! Todo nome que vem de dentro de um torrent passa por aqui antes de virar caminho no disco.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use icu_normalizer::DecomposingNormalizerBorrowed;

use crate::contract::{Error, Preview};

const MAX_BYTES: usize = 255;

/// Regras de nome do sistema de arquivos. Vêm por parâmetro para as do Windows serem testadas em qualquer lugar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    windows: bool,
}

impl Rules {
    pub const fn unix() -> Self {
        Self { windows: false }
    }

    pub const fn windows() -> Self {
        Self { windows: true }
    }

    pub const fn for_this_system() -> Self {
        Self {
            windows: cfg!(windows),
        }
    }
}

/// Aceita só um nome que fique dentro da pasta em que for criado.
///
/// # Errors
/// `Error::PathRejected` com o nome e o motivo.
pub fn validate(name: &str, rules: Rules) -> Result<(), Error> {
    let Some(reason) = rejection_reason(name, rules) else {
        return Ok(());
    };
    Err(Error::PathRejected {
        name: name.to_owned(),
        reason: reason.to_owned(),
    })
}

fn rejection_reason(name: &str, rules: Rules) -> Option<&'static str> {
    if name.is_empty() {
        return Some("está vazio");
    }
    if matches!(name, "." | "..") {
        return Some("sai da pasta do torrent");
    }
    if name.contains(['/', '\\']) {
        return Some("tem separador de pasta");
    }
    if name.contains(char::is_control) {
        return Some("tem caractere de controle");
    }
    if name.len() > MAX_BYTES {
        return Some("passa de 255 bytes");
    }
    if !rules.windows {
        return None;
    }
    if name.contains([':', '<', '>', '"', '|', '?', '*']) {
        return Some("tem caractere que o Windows não aceita");
    }
    if name.ends_with(['.', ' ']) {
        return Some("termina com ponto ou espaço, o que o Windows não aceita");
    }
    if reserved_on_windows(name) {
        return Some("é reservado pelo Windows");
    }
    None
}

/// `NUL.txt` também é o dispositivo `NUL`.
fn reserved_on_windows(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(port) = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut letters = port.chars();
    matches!(letters.next(), Some('1'..='9' | '¹' | '²' | '³')) && letters.next().is_none()
}

/// Junta os componentes de um arquivo do torrent, validando cada um.
///
/// # Errors
/// `Error::PathRejected` no primeiro nome perigoso, ou se não houver nenhum.
pub fn relative<Name: AsRef<str>>(components: &[Name], rules: Rules) -> Result<PathBuf, Error> {
    if components.is_empty() {
        validate("", rules)?;
    }
    let mut path = PathBuf::new();
    for component in components {
        validate(component.as_ref(), rules)?;
        path.push(component.as_ref());
    }
    Ok(path)
}

/// Pasta final do torrent: `<pasta>/<nome>` quando ele tem pasta própria, `<pasta>` quando é um arquivo solto.
pub fn destination(dir: &Path, preview: &Preview) -> PathBuf {
    match &preview.root {
        Some(root) => dir.join(root),
        None => dir.to_owned(),
    }
}

/// O que o disco considera o mesmo nome: macOS e Windows não diferenciam maiúsculas,
/// e o macOS também não diferencia acento composto de decomposto.
fn key(path: &Path) -> String {
    // Minúscula e depois maiúscula: só uma delas não iguala "ẞ" e "SS", nem os dois sigmas.
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&path.to_string_lossy())
        .to_lowercase()
        .to_uppercase()
}

/// Primeiro caminho que cairia no mesmo arquivo de um anterior da lista.
pub fn duplicate(paths: &[PathBuf]) -> Option<&Path> {
    let mut seen = HashSet::new();
    paths
        .iter()
        .find(|path| !seen.insert(key(path)))
        .map(PathBuf::as_path)
}

/// Primeiro caminho de `added` que cairia no mesmo arquivo de um de `taken`.
pub fn conflict<'a>(added: &'a [PathBuf], taken: &[PathBuf]) -> Option<&'a Path> {
    let taken: HashSet<_> = taken.iter().map(|path| key(path)).collect();
    added
        .iter()
        .find(|new| taken.contains(&key(new)))
        .map(PathBuf::as_path)
}

/// Se, para o disco, os dois são o mesmo lugar ou um fica dentro do outro.
pub fn overlap(one: &Path, other: &Path) -> bool {
    let (one, other) = (PathBuf::from(key(one)), PathBuf::from(key(other)));
    one.starts_with(&other) || other.starts_with(&one)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Id;

    const BOTH: [Rules; 2] = [Rules::unix(), Rules::windows()];

    fn accepts(name: &str, rules: Rules) -> bool {
        validate(name, rules).is_ok()
    }

    #[test]
    fn rejects_on_every_system() {
        let long = "a".repeat(256);
        let dangerous = [
            "",
            ".",
            "..",
            "a/b",
            "/etc",
            "a\\b",
            "\\\\servidor",
            "a\nb",
            "a\0b",
            "a\u{7f}",
            &long,
        ];
        for name in dangerous {
            for rules in BOTH {
                assert!(!accepts(name, rules), "{name:?} with {rules:?}");
            }
        }
    }

    #[test]
    fn limit_is_in_bytes_and_not_in_letters() {
        assert!(accepts(&"a".repeat(255), Rules::unix()));
        assert!(!accepts(&"é".repeat(128), Rules::unix()));
    }

    #[test]
    fn windows_rules_apply_only_on_windows() {
        let unix_only = [
            "C:", "a: b.txt", "E.T.", "fim ", "CON", "nul", "NUL.txt", "aux .log", "COM1",
            "lpt9.dat", "COM¹", "o que?", "a*b", "a|b", "<a>", "\"a\"",
        ];
        for name in unix_only {
            assert!(accepts(name, Rules::unix()), "{name:?} on unix");
            assert!(!accepts(name, Rules::windows()), "{name:?} on windows");
        }
    }

    #[test]
    fn common_names_pass_on_every_system() {
        let common = [
            "leia-me.txt",
            "São João 2025",
            ".oculto",
            "CONTO.txt",
            "COM10",
            "...a",
            "..b",
            "日本.iso",
        ];
        for name in common {
            for rules in BOTH {
                assert!(accepts(name, rules), "{name:?} with {rules:?}");
            }
        }
    }

    #[test]
    fn rejection_says_the_name_and_the_reason() {
        let error = relative(&["fotos", ".."], Rules::unix()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "torrent recusado: o nome \"..\" sai da pasta do torrent"
        );
    }

    #[test]
    fn relative_joins_valid_components() {
        let path = relative(&["E.T.", "a: b.txt"], Rules::unix()).unwrap();
        assert_eq!(path, Path::new("E.T.").join("a: b.txt"));
    }

    #[test]
    fn relative_without_components_is_rejected() {
        assert!(relative::<&str>(&[], Rules::unix()).is_err());
    }

    fn preview(root: Option<&str>) -> Preview {
        Preview {
            id: Id([0; 20]),
            name: "x".into(),
            total: 0,
            root: root.map(Into::into),
            files: vec![],
        }
    }

    #[test]
    fn torrent_with_a_dir_goes_to_its_own_subdir() {
        let dir = Path::new("Downloads");
        assert_eq!(destination(dir, &preview(Some("album"))), dir.join("album"));
    }

    #[test]
    fn single_file_torrent_goes_straight_to_the_dir() {
        let dir = Path::new("Downloads");
        assert_eq!(destination(dir, &preview(None)), dir);
    }

    #[test]
    fn conflict_ignores_case() {
        let added = [
            PathBuf::from("d/outro.txt"),
            PathBuf::from("d/ÁUDIO/Leia-Me.TXT"),
        ];
        let taken = [PathBuf::from("d/áudio/leia-me.txt")];
        assert_eq!(conflict(&added, &taken), Some(added[1].as_path()));
    }

    /// Pares que o APFS, conferido com arquivos de verdade, trata como o mesmo nome.
    #[test]
    fn conflict_ignores_what_the_disk_ignores() {
        let pairs = [
            ("caf\u{e9}", "cafe\u{301}"),
            ("CAF\u{c9}", "cafe\u{301}"),
            ("stra\u{df}e", "STRASSE"),
            ("\u{1e9e}", "ss"),
            ("ΟΣ", "οσ"),
            ("ος", "οσ"),
            ("\u{212a}", "k"),
        ];
        for (one, other) in pairs {
            let (new, taken) = ([PathBuf::from(one)], [PathBuf::from(other)]);
            assert!(conflict(&new, &taken).is_some(), "{one} and {other}");
        }
    }

    #[test]
    fn different_paths_do_not_conflict() {
        let added = [PathBuf::from("d/a/leia-me.txt")];
        let taken = [PathBuf::from("d/b/leia-me.txt")];
        assert_eq!(conflict(&added, &taken), None);
    }

    #[test]
    fn places_overlap_when_one_contains_the_other_as_the_disk_sees_it() {
        let cases = [
            ("d/Fotos", "d/fotos", true),
            ("d/fotos", "d/fotos/dia 1", true),
            ("d/fotos/dia 1", "d/fotos", true),
            ("d/fotos", "d/fotos-da-serra", false),
            ("d/fotos", "e/fotos", false),
        ];
        for (one, other, expected) in cases {
            let overlapping = overlap(Path::new(one), Path::new(other));
            assert_eq!(overlapping, expected, "{one} and {other}");
        }
    }
}
