/// Nombre maximal de décimales utiles d'un `f64` fini (`2^-1074`).
const MAX_DECIMAL_PRECISION: u32 = 1074;
/// Capacité suffisante pour `f64::MAX` formaté avec 1074 décimales.
const FORMAT_BUFFER_CAPACITY: usize = 1536;

struct FormatBuffer {
    bytes: [u8; FORMAT_BUFFER_CAPACITY],
    len: usize,
}

impl FormatBuffer {
    const fn new() -> Self {
        Self {
            bytes: [0; FORMAT_BUFFER_CAPACITY],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl std::fmt::Write for FormatBuffer {
    fn write_str(&mut self, value: &str) -> std::fmt::Result {
        let end = self.len.checked_add(value.len()).ok_or(std::fmt::Error)?;
        if end > self.bytes.len() {
            return Err(std::fmt::Error);
        }
        self.bytes[self.len..end].copy_from_slice(value.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// Arrondi décimal compatible avec `round(x, n)` de Python.
///
/// L'implémentation passe par le formatage décimal de la valeur binaire, comme
/// Python, au lieu de multiplier puis d'arrondir. Cela évite les écarts sur les
/// demi-valeurs (par exemple `round(0.60005, 4) == 0.6`). Le formatage et le
/// parsing se font dans un buffer pile : aucun `String` n'est alloué sur le
/// chemin courant.
pub fn round_to(value: f64, decimals: u32) -> f64 {
    if !value.is_finite() {
        return value;
    }
    // Au-delà de la dernière décimale non nulle d'un f64, l'arrondi est
    // l'identité et formater des milliards de zéros serait inutile.
    if decimals > MAX_DECIMAL_PRECISION {
        return value;
    }
    let precision = decimals as usize;
    let mut buffer = FormatBuffer::new();
    if std::fmt::Write::write_fmt(&mut buffer, format_args!("{value:.precision$}")).is_ok() {
        return buffer.as_str().parse::<f64>().unwrap_or(value);
    }
    format!("{value:.precision$}")
        .parse::<f64>()
        .unwrap_or(value)
}

pub fn round2(value: f64) -> f64 {
    round_to(value, 2)
}

pub fn round4(value: f64) -> f64 {
    round_to(value, 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_common_values() {
        assert!((round4(0.123_456) - 0.123_5).abs() < 1e-12);
        assert!((round2(123.456) - 123.46).abs() < 1e-12);
    }

    #[test]
    fn matches_python_half_cases() {
        assert_eq!(round4(0.60005), 0.6);
        assert_eq!(round4(0.45125), 0.4512);
        assert_eq!(round4(0.79675), 0.7967);
        assert_eq!(round2(2919.125), 2919.12);
        assert_eq!(round2(2.675), 2.67);
    }

    #[test]
    fn stack_formatting_matches_reference_rounding() {
        let values = [
            -123.456,
            -0.000_05,
            -0.0,
            0.0,
            1.234_567_890_123_456_7,
            99.995,
            2.5,
            f64::MAX,
            f64::MIN_POSITIVE,
            5e-324,
        ];
        for value in values {
            for decimals in [
                0_u32,
                1,
                2,
                3,
                4,
                6,
                12,
                17,
                52,
                1000,
                MAX_DECIMAL_PRECISION,
            ] {
                let expected = format!("{value:.precision$}", precision = decimals as usize)
                    .parse::<f64>()
                    .unwrap();
                assert_eq!(
                    round_to(value, decimals).to_bits(),
                    expected.to_bits(),
                    "value={value} decimals={decimals}"
                );
            }
        }
    }

    #[test]
    fn huge_precision_is_identity_and_non_finite_is_preserved() {
        assert_eq!(round_to(1.234_567_89, u32::MAX), 1.234_567_89);
        assert!(round_to(f64::NAN, 2).is_nan());
        assert_eq!(round_to(f64::INFINITY, 2), f64::INFINITY);
        assert_eq!(round_to(f64::NEG_INFINITY, 2), f64::NEG_INFINITY);
    }
}
