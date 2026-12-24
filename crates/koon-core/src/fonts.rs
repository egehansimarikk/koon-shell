//! The shell's fonts (`DESIGN.md` § 3).
//!
//! iced's default fonts are the generic sans-serif and monospace families;
//! [`init`] points those at Inter and JetBrains Mono, or at the first
//! installed fallback, so no component names a family. Fonts are not
//! bundled: a missing one is logged.

use std::sync::Once;

use iced::advanced::graphics::text::{cosmic_text::fontdb, font_system};

/// UI font, best first. The variable build of Inter has its own name.
const SANS: [&str; 5] = [
    "Inter",
    "Inter Variable",
    "Cantarell",
    "Noto Sans",
    "DejaVu Sans",
];
const MONO: [&str; 4] = [
    "JetBrains Mono",
    "JetBrainsMono Nerd Font",
    "Noto Sans Mono",
    "DejaVu Sans Mono",
];

/// The first of `candidates` that is installed.
fn pick<'a>(
    candidates: impl IntoIterator<Item = &'a str>,
    installed: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    candidates.into_iter().find(|name| installed(name))
}

/// Select the fonts, once per process and before the first text is laid
/// out. `preferred` is `[appearance].font` (empty = Inter).
pub fn init(preferred: &str) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| select(preferred.trim()));
}

fn select(preferred: &str) {
    let Ok(mut system) = font_system().write() else {
        return;
    };
    let db = system.raw().db_mut();
    let families: std::collections::HashSet<String> = db
        .faces()
        .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
        .collect();
    let installed = |name: &str| families.contains(name);

    if !preferred.is_empty() && !installed(preferred) {
        log::warn!("font \"{preferred}\" ([appearance].font) is not installed");
    }
    let wanted = (!preferred.is_empty()).then_some(preferred);
    match pick(wanted.into_iter().chain(SANS), installed) {
        Some(name) => {
            if wanted.is_none() && !name.starts_with("Inter") {
                log::warn!("the Inter font is not installed: using {name}");
            }
            add_weights(db, name);
            db.set_sans_serif_family(name);
        }
        None => log::warn!("none of the UI fonts {SANS:?} is installed"),
    }
    match pick(MONO, installed) {
        Some(name) => db.set_monospace_family(name),
        None => log::warn!("none of the monospace fonts {MONO:?} is installed"),
    }
}

/// Weights the shell uses besides regular.
const WEIGHTS: [u16; 3] = [500, 600, 700];

/// Make every weight of a variable `family` available. The font database
/// lists a variable font once, at its default weight, and the text layout
/// takes any other weight from a different family; an entry per weight lets
/// it find the right file, whose weight axis it then sets by itself.
fn add_weights(db: &mut fontdb::Database, family: &str) {
    let faces: Vec<fontdb::FaceInfo> = db
        .faces()
        .filter(|f| f.style == fontdb::Style::Normal && f.families.iter().any(|(n, _)| n == family))
        .cloned()
        .collect();
    let Some(variable) = faces
        .iter()
        .find(|f| db.with_face_data(f.id, |data, _| is_variable(data)) == Some(true))
    else {
        return;
    };
    for weight in WEIGHTS.map(fontdb::Weight) {
        if faces.iter().all(|f| f.weight != weight) {
            db.push_face_info(fontdb::FaceInfo {
                weight,
                ..variable.clone()
            });
        }
    }
}

/// Whether an sfnt font file has a variation axis table (`fvar`).
fn is_variable(data: &[u8]) -> bool {
    let tables = data
        .get(4..6)
        .map_or(0, |n| usize::from(u16::from_be_bytes([n[0], n[1]])));
    data.get(12..).is_some_and(|directory| {
        directory
            .as_chunks::<16>()
            .0
            .iter()
            .take(tables)
            .any(|record| record.starts_with(b"fvar"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_first_installed_family() {
        let has = |set: &'static [&'static str]| move |name: &str| set.contains(&name);
        assert_eq!(
            pick(SANS, has(&["Noto Sans", "Inter Variable"])),
            Some("Inter Variable")
        );
        assert_eq!(
            pick(
                ["Ubuntu"].into_iter().chain(SANS),
                has(&["Ubuntu", "Inter"])
            ),
            Some("Ubuntu")
        );
        assert_eq!(pick(MONO, has(&[])), None);
    }

    #[test]
    fn recognises_variable_fonts() {
        let mut font = vec![0, 1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0];
        for tag in [b"cmap", b"fvar"] {
            font.extend_from_slice(tag);
            font.extend_from_slice(&[0; 12]);
        }
        assert!(is_variable(&font));
        assert!(!is_variable(&font[..28]));
        assert!(!is_variable(b"OTTO"));
    }
}
