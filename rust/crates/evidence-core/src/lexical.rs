//! Text analysis shared by every index. Codes are split separately and never normalized.
use unicode_normalization::UnicodeNormalization;

/// Optional, deliberately narrow Ukrainian day inflection handling.
pub fn ukrainian_terms(word: &str) -> &str {
    match word {
        "день" | "дня" | "дні" | "днів" | "днями" | "дням" | "днях" => {
            "день"
        }
        _ => word,
    }
}

/// Combining marks belong to the character before them, which prevents partial matches.
pub fn is_code_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '-' | '_')
        || unicode_normalization::char::is_combining_mark(c)
}

pub fn code_tokens(query: &str) -> impl Iterator<Item = &str> {
    query.split(|c: char| !is_code_char(c))
}

/// Normalize, lowercase and split free text.
pub fn tokens(input: &str, analyzer: Option<fn(&str) -> &str>) -> Vec<String> {
    input
        .nfkc()
        .collect::<String>()
        // U+02BC is a letter in Unicode but writes the same apostrophe as ' and ’.
        .split(|c: char| (!c.is_alphanumeric() && c != '-' && c != '_') || c == '\u{2bc}')
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .map(|s| {
            let lower = s.to_lowercase();
            if let Some(analyze) = analyzer {
                analyze(&lower).to_owned()
            } else {
                lower
            }
        })
        .collect()
}
