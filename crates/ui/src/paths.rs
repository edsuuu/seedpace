//! Caminho como a pessoa lê e digita: a pasta dela vira `~`.

use std::path::{Path, PathBuf};

pub fn shorten(home: Option<&Path>, path: &Path) -> String {
    let Some(rest) = home.and_then(|home| path.strip_prefix(home).ok()) else {
        return path.display().to_string();
    };
    if rest.as_os_str().is_empty() {
        return "~".to_owned();
    }
    Path::new("~").join(rest).display().to_string()
}

pub fn expand(home: Option<&Path>, text: &str) -> PathBuf {
    let path = Path::new(text);
    match (home, path.strip_prefix("~")) {
        (Some(home), Ok(rest)) => home.join(rest),
        _ => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_becomes_a_tilde_and_back() {
        // Cada sistema com o separador dele.
        let native = |text: &str| text.replace('/', std::path::MAIN_SEPARATOR_STR);
        let home = native("/casa");
        let home = Some(Path::new(&home));
        for (full, short) in [
            ("/casa", "~"),
            ("/casa/Downloads/x", "~/Downloads/x"),
            ("/casamento/x", "/casamento/x"),
            ("/outra", "/outra"),
        ] {
            let (full, short) = (native(full), native(short));
            assert_eq!(shorten(home, Path::new(&full)), short);
            assert_eq!(expand(home, &short), Path::new(&full));
        }
        assert_eq!(expand(None, "~/x"), Path::new("~/x"));
    }
}
