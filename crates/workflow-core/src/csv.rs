//! Découpage CSV minimal conforme RFC 4180 pour les lignes de production.
//!
//! Les fichiers de STEP4, A4 et d'autres étapes sont lus ligne par ligne :
//! ce module retire le BOM UTF-8 éventuel, respecte les champs entre
//! guillemets, les virgules contenues dans un champ et les guillemets
//! doublés (`""`). Il ne gère pas les champs multi-lignes.

/// Découpe une ligne CSV en champs, en retirant les guillemets et le BOM.
///
/// Les espaces autour des champs ne sont pas modifiés : les appelants les
/// triment lorsqu'ils interprètent une valeur numérique, et les en-têtes
/// restent comparés tels quels.
pub fn split_csv_line(line: &str) -> Vec<String> {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let mut values = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut at_field_start = true;
    let mut chars = line.chars().peekable();

    while let Some(character) = chars.next() {
        if quoted {
            if character == '"' {
                if chars.peek() == Some(&'"') {
                    current.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                current.push(character);
            }
            continue;
        }
        match character {
            ',' => {
                values.push(std::mem::take(&mut current));
                at_field_start = true;
            }
            '"' if at_field_start => {
                quoted = true;
                at_field_start = false;
            }
            _ => {
                current.push(character);
                at_field_start = false;
            }
        }
    }
    values.push(current);
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_lines_and_preserves_empty_fields() {
        assert_eq!(split_csv_line("a,b,c"), vec!["a", "b", "c"]);
        assert_eq!(split_csv_line("a,b,"), vec!["a", "b", ""]);
        assert_eq!(split_csv_line(""), vec![""]);
    }

    #[test]
    fn parses_quoted_fields_with_commas_and_escaped_quotes() {
        assert_eq!(
            split_csv_line(r#""Frame In","00:00:02,120","dit ""ok"""#),
            vec!["Frame In", "00:00:02,120", "dit \"ok\""]
        );
    }

    #[test]
    fn strips_utf8_bom_from_the_first_field() {
        assert_eq!(
            split_csv_line("\u{feff}\"Frame In\",Frame Out"),
            vec!["Frame In", "Frame Out"]
        );
    }

    #[test]
    fn quotes_in_the_middle_of_an_unquoted_field_stay_literal() {
        assert_eq!(split_csv_line(r#"abc"def,ghi"#), vec![r#"abc"def"#, "ghi"]);
    }
}
