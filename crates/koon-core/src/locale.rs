//! Locale helpers shared by every component that shows dates.

use chrono::Locale;

/// Map `$LC_ALL` / `$LC_TIME` / `$LANG` (e.g. `tr_TR.UTF-8`) to a chrono
/// locale for localised day and month names.
pub fn system_locale() -> Locale {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .and_then(|v| parse_locale(&v))
        .unwrap_or(Locale::en_US)
}

/// `tr_TR.UTF-8@euro` → `tr_TR`.
pub fn parse_locale(raw: &str) -> Option<Locale> {
    let base = raw.split(['.', '@']).next().unwrap_or_default();
    Locale::try_from(base).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_posix_locale_names() {
        assert_eq!(parse_locale("tr_TR.UTF-8"), Some(Locale::tr_TR));
        assert_eq!(parse_locale("C"), None);
    }
}
