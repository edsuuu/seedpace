//! Números como a pessoa lê, em português, e a leitura dos que ela digita.

use std::time::Duration;

const UNIDADES: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];

/// `1536` vira `1,5 KiB`.
pub fn bytes(quantidade: u64) -> String {
    let mut valor = quantidade as f64;
    let mut unidade = 0;
    // 1023,95 arredondaria para "1024,0": sobe a unidade antes.
    while valor >= 1023.95 && unidade < UNIDADES.len() - 1 {
        valor /= 1024.0;
        unidade += 1;
    }
    if unidade == 0 {
        return format!("{quantidade} B");
    }
    format!("{valor:.1} {}", UNIDADES[unidade]).replace('.', ",")
}

pub fn velocidade(bytes_por_segundo: u64) -> String {
    format!("{}/s", bytes(bytes_por_segundo))
}

/// As duas maiores unidades: `2 d 3 h`, `4 min 10 s`. Sem previsão, `∞`.
pub fn tempo_restante(resta: Option<Duration>) -> String {
    let Some(resta) = resta else {
        return "∞".to_owned();
    };
    let segundos = resta.as_secs();
    let (dias, horas, minutos) = (segundos / 86_400, segundos / 3600 % 24, segundos / 60 % 60);
    if dias > 0 {
        return format!("{dias} d {horas} h");
    }
    if horas > 0 {
        return format!("{horas} h {minutos} min");
    }
    if minutos > 0 {
        return format!("{minutos} min {} s", segundos % 60);
    }
    format!("{segundos} s")
}

/// Arredonda para baixo: só mostra 100% quando acabou.
pub fn porcentagem(parte: u64, total: u64) -> String {
    if total == 0 {
        return "0%".to_owned();
    }
    let inteiro = u128::from(parte.min(total)) * 100 / u128::from(total);
    format!("{inteiro}%")
}

pub fn ratio(enviado: u64, tamanho: u64) -> String {
    if tamanho == 0 {
        return "0,00".to_owned();
    }
    format!("{:.2}", enviado as f64 / tamanho as f64).replace('.', ",")
}

/// Lê `500K`, `2M`, `1,5G` ou bytes puros, em múltiplos de 1024. Aceita também `2MB`, `2MiB` e `2 MiB/s`.
///
/// # Errors
/// Texto que não é número positivo com uma dessas unidades, ou que não cabe em `u64`.
pub fn ler_bytes(texto: &str) -> Result<u64, String> {
    let invalido = || format!("\"{texto}\" não é um tamanho; use, por exemplo, 500K ou 2M");
    let limpo = texto.trim().to_uppercase().replace(',', ".");
    let limpo = limpo.strip_suffix("/S").unwrap_or(&limpo);
    let corte = limpo
        .find(|letra: char| !letra.is_ascii_digit() && letra != '.')
        .unwrap_or(limpo.len());
    let (numero, unidade) = limpo.split_at(corte);
    let expoente = match unidade.trim() {
        "" | "B" => 0,
        "K" | "KB" | "KIB" => 1,
        "M" | "MB" | "MIB" => 2,
        "G" | "GB" | "GIB" => 3,
        "T" | "TB" | "TIB" => 4,
        _ => return Err(invalido()),
    };
    let numero: f64 = numero.parse().map_err(|_| invalido())?;
    let total = numero * 1024f64.powi(expoente);
    if total >= u64::MAX as f64 {
        return Err(invalido());
    }
    Ok(total as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_usa_virgula_e_sobe_a_unidade_na_hora_certa() {
        let casos = [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1,0 KiB"),
            (1536, "1,5 KiB"),
            (1024 * 1024 - 1, "1,0 MiB"),
            (3 << 30, "3,0 GiB"),
            (u64::MAX, "16777216,0 TiB"),
        ];
        for (quantidade, esperado) in casos {
            assert_eq!(bytes(quantidade), esperado);
        }
    }

    #[test]
    fn velocidade_e_por_segundo() {
        assert_eq!(velocidade(1_258_291), "1,2 MiB/s");
    }

    #[test]
    fn tempo_mostra_as_duas_maiores_unidades() {
        let casos = [
            (0, "0 s"),
            (59, "59 s"),
            (250, "4 min 10 s"),
            (7500, "2 h 5 min"),
            (183_600, "2 d 3 h"),
        ];
        for (segundos, esperado) in casos {
            assert_eq!(
                tempo_restante(Some(Duration::from_secs(segundos))),
                esperado
            );
        }
        assert_eq!(tempo_restante(None), "∞");
    }

    #[test]
    fn porcentagem_so_chega_a_cem_no_fim() {
        assert_eq!(porcentagem(9_999, 10_000), "99%");
        assert_eq!(porcentagem(10_000, 10_000), "100%");
        assert_eq!(porcentagem(u64::MAX, u64::MAX), "100%");
        assert_eq!(porcentagem(0, 0), "0%");
    }

    #[test]
    fn ratio_com_duas_casas() {
        assert_eq!(ratio(38, 100), "0,38");
        assert_eq!(ratio(5, 0), "0,00");
    }

    #[test]
    fn ler_bytes_aceita_as_formas_comuns() {
        let casos = [
            ("0", 0),
            ("700", 700),
            ("500K", 500 << 10),
            ("2m", 2 << 20),
            ("1,5G", 3 << 29),
            ("2 MiB/s", 2 << 20),
        ];
        for (texto, esperado) in casos {
            assert_eq!(ler_bytes(texto), Ok(esperado), "{texto}");
        }
    }

    #[test]
    fn ler_bytes_recusa_o_que_nao_e_tamanho() {
        for texto in ["", "M", "-1", "2X", "1.2.3", "inf", "99999999999T"] {
            assert!(ler_bytes(texto).is_err(), "{texto}");
        }
    }
}
