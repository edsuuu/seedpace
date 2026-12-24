//! Números como a pessoa lê, em português, e a leitura dos que ela digita.

use std::time::Duration;

const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];

/// `1536` vira `1,5 KiB`.
pub fn bytes(amount: u64) -> String {
    let mut value = amount as f64;
    let mut unit = 0;
    // 1023,95 arredondaria para "1024,0": sobe a unidade antes.
    while value >= 1023.95 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{amount} B");
    }
    format!("{value:.1} {}", UNITS[unit]).replace('.', ",")
}

pub fn rate(bytes_per_second: u64) -> String {
    format!("{}/s", bytes(bytes_per_second))
}

/// As duas maiores unidades: `2 d 3 h`, `4 min 10 s`. Sem previsão, `∞`.
pub fn time_left(eta: Option<Duration>) -> String {
    let Some(eta) = eta else {
        return "∞".to_owned();
    };
    let seconds = eta.as_secs();
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    if days > 0 {
        return format!("{days} d {hours} h");
    }
    if hours > 0 {
        return format!("{hours} h {minutes} min");
    }
    if minutes > 0 {
        return format!("{minutes} min {} s", seconds % 60);
    }
    format!("{seconds} s")
}

/// Arredonda para baixo: só mostra 100% quando acabou.
pub fn percent(part: u64, total: u64) -> String {
    if total == 0 {
        return "0%".to_owned();
    }
    let whole = u128::from(part.min(total)) * 100 / u128::from(total);
    format!("{whole}%")
}

pub fn ratio(uploaded: u64, size: u64) -> String {
    if size == 0 {
        return "0,00".to_owned();
    }
    format!("{:.2}", uploaded as f64 / size as f64).replace('.', ",")
}

/// Lê `500K`, `2M`, `1,5G` ou bytes puros, em múltiplos de 1024. Aceita também `2MB`, `2MiB` e `2 MiB/s`.
///
/// # Errors
/// Texto que não é número positivo com uma dessas unidades, ou que não cabe em `u64`.
pub fn parse_bytes(text: &str) -> Result<u64, String> {
    let invalid = || format!("\"{text}\" não é um tamanho; use, por exemplo, 500K ou 2M");
    let clean = text.trim().to_uppercase().replace(',', ".");
    let clean = clean.strip_suffix("/S").unwrap_or(&clean);
    let cut = clean
        .find(|letter: char| !letter.is_ascii_digit() && letter != '.')
        .unwrap_or(clean.len());
    let (number, unit) = clean.split_at(cut);
    let exponent = match unit.trim() {
        "" | "B" => 0,
        "K" | "KB" | "KIB" => 1,
        "M" | "MB" | "MIB" => 2,
        "G" | "GB" | "GIB" => 3,
        "T" | "TB" | "TIB" => 4,
        _ => return Err(invalid()),
    };
    let number: f64 = number.parse().map_err(|_| invalid())?;
    let total = number * 1024f64.powi(exponent);
    if total >= u64::MAX as f64 {
        return Err(invalid());
    }
    Ok(total as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_uses_a_comma_and_moves_up_a_unit_at_the_right_time() {
        let cases = [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1,0 KiB"),
            (1536, "1,5 KiB"),
            (1024 * 1024 - 1, "1,0 MiB"),
            (3 << 30, "3,0 GiB"),
            (u64::MAX, "16777216,0 TiB"),
        ];
        for (amount, expected) in cases {
            assert_eq!(bytes(amount), expected);
        }
    }

    #[test]
    fn rate_is_per_second() {
        assert_eq!(rate(1_258_291), "1,2 MiB/s");
    }

    #[test]
    fn time_shows_the_two_largest_units() {
        let cases = [
            (0, "0 s"),
            (59, "59 s"),
            (250, "4 min 10 s"),
            (7500, "2 h 5 min"),
            (183_600, "2 d 3 h"),
        ];
        for (seconds, expected) in cases {
            assert_eq!(time_left(Some(Duration::from_secs(seconds))), expected);
        }
        assert_eq!(time_left(None), "∞");
    }

    #[test]
    fn percent_reaches_one_hundred_only_at_the_end() {
        assert_eq!(percent(9_999, 10_000), "99%");
        assert_eq!(percent(10_000, 10_000), "100%");
        assert_eq!(percent(u64::MAX, u64::MAX), "100%");
        assert_eq!(percent(0, 0), "0%");
    }

    #[test]
    fn ratio_has_two_decimals() {
        assert_eq!(ratio(38, 100), "0,38");
        assert_eq!(ratio(5, 0), "0,00");
    }

    #[test]
    fn parse_bytes_accepts_the_common_forms() {
        let cases = [
            ("0", 0),
            ("700", 700),
            ("500K", 500 << 10),
            ("2m", 2 << 20),
            ("1,5G", 3 << 29),
            ("2 MiB/s", 2 << 20),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_bytes(text), Ok(expected), "{text}");
        }
    }

    #[test]
    fn parse_bytes_rejects_what_is_not_a_size() {
        for text in ["", "M", "-1", "2X", "1.2.3", "inf", "99999999999T"] {
            assert!(parse_bytes(text).is_err(), "{text}");
        }
    }
}
