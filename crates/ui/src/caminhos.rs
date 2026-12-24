//! Caminho como a pessoa lê e digita: a pasta dela vira `~`.

use std::path::{Path, PathBuf};

pub fn curto(casa: Option<&Path>, path: &Path) -> String {
    let Some(resto) = casa.and_then(|casa| path.strip_prefix(casa).ok()) else {
        return path.display().to_string();
    };
    if resto.as_os_str().is_empty() {
        return "~".to_owned();
    }
    Path::new("~").join(resto).display().to_string()
}

pub fn por_extenso(casa: Option<&Path>, texto: &str) -> PathBuf {
    let path = Path::new(texto);
    match (casa, path.strip_prefix("~")) {
        (Some(casa), Ok(resto)) => casa.join(resto),
        _ => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasta_da_pessoa_vira_til_e_volta() {
        // Cada sistema com o separador dele.
        let nativo = |texto: &str| texto.replace('/', std::path::MAIN_SEPARATOR_STR);
        let casa = nativo("/casa");
        let casa = Some(Path::new(&casa));
        for (inteiro, curto_) in [
            ("/casa", "~"),
            ("/casa/Downloads/x", "~/Downloads/x"),
            ("/casamento/x", "/casamento/x"),
            ("/outra", "/outra"),
        ] {
            let (inteiro, curto_) = (nativo(inteiro), nativo(curto_));
            assert_eq!(curto(casa, Path::new(&inteiro)), curto_);
            assert_eq!(por_extenso(casa, &curto_), Path::new(&inteiro));
        }
        assert_eq!(por_extenso(None, "~/x"), Path::new("~/x"));
    }
}
