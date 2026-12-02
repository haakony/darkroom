//! Lightroom stores a colour label as the label's text in the catalog's label set and
//! language, not as a colour; this maps the texts we know to our labels 1-5.

/// Red, Yellow, Green, Blue, Purple, per label set or language.
const NAMES: &[[&str; 5]] = &[
    ["Red", "Yellow", "Green", "Blue", "Purple"],
    // German, French, Italian, Spanish, Portuguese, Dutch, Swedish.
    ["Rot", "Gelb", "Grün", "Blau", "Lila"],
    ["Rouge", "Jaune", "Vert", "Bleu", "Violet"],
    ["Rosso", "Giallo", "Verde", "Blu", "Viola"],
    ["Rojo", "Amarillo", "Verde", "Azul", "Morado"],
    ["Vermelho", "Amarelo", "Verde", "Azul", "Roxo"],
    ["Rood", "Geel", "Groen", "Blauw", "Paars"],
    ["Röd", "Gul", "Grön", "Blå", "Lila"],
    // Japanese, Simplified Chinese, Korean.
    ["レッド", "イエロー", "グリーン", "ブルー", "パープル"],
    ["红色", "黄色", "绿色", "蓝色", "紫色"],
    ["빨간색", "노란색", "녹색", "파란색", "자주색"],
    // Lightroom's other built-in label sets: "Review Status" and "Bridge Default".
    [
        "To Delete",
        "Color Correction Needed",
        "Good to Use",
        "Retouching Needed",
        "To Print",
    ],
    ["Select", "Second", "Approved", "Review", "To Do"],
];

/// Extra spellings seen in the wild.
const ALIASES: &[(&str, u8)] = &[("Púrpura", 5), ("Violeta", 5), ("Purpur", 5)];

/// `Some(0)` for no label, `Some(1..=5)` for a known label, `None` for text we cannot place.
pub fn label(text: &str) -> Option<u8> {
    let t = text.trim();
    if t.is_empty() {
        return Some(0);
    }
    let t = t.to_lowercase();
    for set in NAMES {
        if let Some(i) = set.iter().position(|n| n.to_lowercase() == t) {
            return Some(i as u8 + 1);
        }
    }
    ALIASES
        .iter()
        .find(|(n, _)| n.to_lowercase() == t)
        .map(|a| a.1)
}

#[cfg(test)]
mod tests {
    use super::label;

    #[test]
    fn labels_in_sets_and_languages() {
        assert_eq!(label(""), Some(0));
        assert_eq!(label("Red"), Some(1));
        assert_eq!(label(" purple "), Some(5));
        assert_eq!(label("Grün"), Some(3));
        assert_eq!(label("BLEU"), Some(4));
        assert_eq!(label("To Print"), Some(5));
        assert_eq!(label("Approved"), Some(3));
        assert_eq!(label("Lila"), Some(5));
        assert_eq!(label("Teal"), None);
    }
}
