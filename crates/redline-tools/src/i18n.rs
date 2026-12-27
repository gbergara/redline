//! i18n catalogue checks (paper §05, skill redline-i18n): en and es ship together; en-XA is a
//! deterministic pseudo-locale generated from en (vowels doubled outside `{placeholders}`).
//!
//! Checks: identical key sets, non-empty values, matching placeholder names and ICU plural
//! categories, and `en-XA.json` equal to the generated pseudo-locale.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

pub type Catalog = BTreeMap<String, String>;

/// Load a flat JSON object of string → string.
pub fn load_catalog(path: &Path) -> Result<Catalog, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("{}: invalid JSON: {e}", path.display()))?;
    let obj = value
        .as_object()
        .ok_or_else(|| format!("{}: top level must be an object", path.display()))?;
    let mut out = Catalog::new();
    for (k, v) in obj {
        let s = v
            .as_str()
            .ok_or_else(|| format!("{}: key {k:?} is not a string", path.display()))?;
        out.insert(k.clone(), s.to_string());
    }
    Ok(out)
}

/// Placeholder name → sorted ICU plural categories (empty for simple `{name}` placeholders).
pub type MessageShape = BTreeMap<String, Vec<String>>;

/// Inspect a message and return every `{placeholder}` with its plural categories, if any.
pub fn analyze_message(msg: &str) -> Result<MessageShape, String> {
    let chars: Vec<char> = msg.chars().collect();
    let mut i = 0;
    let mut shape = MessageShape::new();

    while i < chars.len() {
        match chars[i] {
            '{' => {
                let start = i + 1;
                let mut depth = 1i32;
                let mut j = start;
                while j < chars.len() && depth > 0 {
                    match chars[j] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    if depth == 0 {
                        break;
                    }
                    j += 1;
                }
                if depth != 0 {
                    return Err("unclosed placeholder".into());
                }
                let inner: String = chars[start..j].iter().collect();
                let mut parts = inner.splitn(2, ',');
                let mut name = parts.next().unwrap_or("").trim().to_string();
                let rest = parts.next().map(str::trim_start);
                let mut categories = Vec::new();
                if let Some(rest) = rest {
                    // `{count, plural, one {..} other {..}}` or `{n, number}` / `{d, date}`.
                    if let Some(after) = rest.strip_prefix("plural") {
                        let after = after.trim_start();
                        let after = after
                            .strip_prefix(',')
                            .ok_or_else(|| "plural placeholder without categories".to_string())?;
                        categories = parse_plural_categories(after)?;
                    } else if let Some(kind) = rest.split(',').next() {
                        name = format!("{name}:{}", kind.trim());
                    }
                }
                if name.is_empty() {
                    return Err("empty placeholder name".into());
                }
                if shape.insert(name.clone(), categories).is_some() {
                    return Err(format!("duplicate placeholder {{{name}}}"));
                }
                i = j + 1;
            }
            '}' => return Err("unmatched closing brace".into()),
            _ => i += 1,
        }
    }
    Ok(shape)
}

fn parse_plural_categories(text: &str) -> Result<Vec<String>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut cats = Vec::new();
    loop {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        while i < chars.len()
            && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '=')
        {
            i += 1;
        }
        if start == i {
            return Err("expected plural category name".into());
        }
        let cat: String = chars[start..i].iter().collect();
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '{' {
            return Err(format!("plural category {cat} has no block"));
        }
        let mut depth = 1i32;
        i += 1;
        while i < chars.len() && depth > 0 {
            match chars[i] {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        if depth != 0 {
            return Err(format!("plural category {cat} block is not closed"));
        }
        cats.push(cat);
    }
    if cats.is_empty() {
        return Err("plural placeholder has no categories".into());
    }
    cats.sort();
    Ok(cats)
}

/// Pseudo-locale rule: double ASCII vowels outside `{...}`; everything inside braces is kept
/// verbatim so placeholders and ICU structure match the base locale.
pub fn pseudo_localize(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len() + msg.len() / 2);
    let mut depth = 0i32;
    for ch in msg.chars() {
        match ch {
            '{' => {
                depth += 1;
                out.push(ch);
            }
            '}' => {
                depth = (depth - 1).max(0);
                out.push(ch);
            }
            c if depth == 0
                && matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'A' | 'E' | 'I' | 'O' | 'U') =>
            {
                out.push(c);
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// Build the en-XA catalogue from en.
pub fn pseudo_catalog(base: &Catalog) -> Catalog {
    base.iter()
        .map(|(k, v)| (k.clone(), pseudo_localize(v)))
        .collect()
}

/// Compare two catalogues for key parity and placeholder/plural parity.
pub fn diff_catalogs(
    base_name: &str,
    base: &Catalog,
    other_name: &str,
    other: &Catalog,
) -> Vec<String> {
    let mut errors = Vec::new();
    for (k, b) in base {
        match other.get(k) {
            None => errors.push(format!(
                "{other_name}: missing key {k:?} (present in {base_name})"
            )),
            Some(o) => {
                if o.trim().is_empty() {
                    errors.push(format!("{other_name}: key {k:?} is empty"));
                }
                if o.trim() != o.as_str() {
                    errors.push(format!(
                        "{other_name}: key {k:?} has leading/trailing whitespace"
                    ));
                }
                match (analyze_message(b), analyze_message(o)) {
                    (Ok(bs), Ok(os)) => {
                        if bs != os {
                            errors.push(format!(
                                "{other_name}: key {k:?} placeholder mismatch: {base_name}={bs:?} vs {other_name}={os:?}"
                            ));
                        }
                    }
                    (Err(e), _) => errors.push(format!("{base_name}: key {k:?}: {e}")),
                    (_, Err(e)) => errors.push(format!("{other_name}: key {k:?}: {e}")),
                }
            }
        }
    }
    for k in other.keys() {
        if !base.contains_key(k) {
            errors.push(format!(
                "{other_name}: extra key {k:?} (not in {base_name})"
            ));
        }
    }
    errors
}

/// Full `i18n check` over a locale directory: en, es and the generated en-XA.
pub fn check_dir(dir: &Path) -> Result<String, Vec<String>> {
    let en_path = dir.join("en.json");
    let es_path = dir.join("es.json");
    let xa_path = dir.join("en-XA.json");
    let en = load_catalog(&en_path).map_err(|e| vec![e])?;
    let es = load_catalog(&es_path).map_err(|e| vec![e])?;

    let mut errors = Vec::new();
    if en.is_empty() {
        errors.push("en.json: catalogue is empty".into());
    }
    for (k, v) in &en {
        if v.trim().is_empty() {
            errors.push(format!("en: key {k:?} is empty"));
        }
    }
    errors.extend(diff_catalogs("en", &en, "es", &es));

    let expected_xa = pseudo_catalog(&en);
    match load_catalog(&xa_path) {
        Ok(xa) => {
            errors.extend(diff_catalogs("en", &en, "en-XA", &xa));
            for (k, want) in &expected_xa {
                if let Some(got) = xa.get(k) {
                    if got != want {
                        errors.push(format!(
                            "en-XA: key {k:?} is stale (run `redline-tools i18n build`): got {got:?}, expected {want:?}"
                        ));
                    }
                }
            }
        }
        Err(e) => errors.push(format!("{e} (run `redline-tools i18n build`)")),
    }

    if errors.is_empty() {
        let mut msg = String::new();
        let ratio = length_growth(&en, &es);
        let _ = write!(
            msg,
            "i18n check ok: en={}, es={}, en-XA={} keys; es/en length ratio {ratio:.2}",
            en.len(),
            es.len(),
            expected_xa.len()
        );
        Ok(msg)
    } else {
        Err(errors)
    }
}

/// Average Spanish/English string-length ratio (a rough overflow signal in CI logs).
pub fn length_growth(en: &Catalog, es: &Catalog) -> f64 {
    let mut en_len = 0usize;
    let mut es_len = 0usize;
    for (k, v) in en {
        if let Some(o) = es.get(k) {
            en_len += v.chars().count();
            es_len += o.chars().count();
        }
    }
    if en_len == 0 {
        1.0
    } else {
        es_len as f64 / en_len as f64
    }
}

/// Write en-XA.json from en.json.
pub fn build_dir(dir: &Path) -> Result<String, Vec<String>> {
    let en = load_catalog(&dir.join("en.json")).map_err(|e| vec![e])?;
    let xa = pseudo_catalog(&en);
    let json = serde_json::to_string_pretty(&xa).map_err(|e| vec![e.to_string()])?;
    let path = dir.join("en-XA.json");
    fs::write(&path, format!("{json}\n")).map_err(|e| vec![format!("{}: {e}", path.display())])?;
    Ok(format!("wrote {} ({} keys)", path.display(), xa.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("redline-tools-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pseudo_locale_doubles_vowels_only_outside_braces() {
        assert_eq!(
            pseudo_localize("Find the red line first."),
            "Fiind thee reed liinee fiirst."
        );
        assert_eq!(
            pseudo_localize("{count, plural, one {# day} other {# days}} left"),
            "{count, plural, one {# day} other {# days}} leeft"
        );
        assert_eq!(pseudo_localize("Redline"), "Reedliinee");
    }

    #[test]
    fn placeholder_shapes_capture_names_and_plural_categories() {
        let simple = analyze_message("Debt service: {share} of revenue").unwrap();
        assert_eq!(simple.get("share"), Some(&vec![]));
        let plural = analyze_message("{count, plural, one {# día} other {# días}}").unwrap();
        assert_eq!(
            plural.get("count"),
            Some(&vec!["one".into(), "other".into()])
        );
        assert!(analyze_message("{broken").is_err());
        assert!(analyze_message("oops }").is_err());
        assert!(analyze_message("{n, plural, }").is_err());
    }

    #[test]
    fn diff_detects_missing_extra_and_mismatched_placeholders() {
        let mut en = Catalog::new();
        en.insert("a".into(), "Hello {name}".into());
        en.insert("b".into(), "{n, plural, one {# day} other {# days}}".into());
        let mut es = en.clone();
        assert!(diff_catalogs("en", &en, "es", &es).is_empty());

        es.insert("a".into(), "Hola {nombre}".into());
        let errs = diff_catalogs("en", &en, "es", &es);
        assert!(errs.iter().any(|e| e.contains("placeholder mismatch")));

        es.insert("a".into(), "Hola {name}".into());
        es.insert("b".into(), "{n, plural, other {# días}}".into());
        assert!(
            diff_catalogs("en", &en, "es", &es)
                .iter()
                .any(|e| e.contains("placeholder mismatch"))
        );

        es.insert("b".into(), "{n, plural, one {# día} other {# días}}".into());
        es.remove("a");
        es.insert("extra".into(), "x".into());
        let errs = diff_catalogs("en", &en, "es", &es);
        assert!(errs.iter().any(|e| e.contains("missing key")));
        assert!(errs.iter().any(|e| e.contains("extra key")));
    }

    #[test]
    fn check_and_build_round_trip_on_a_temp_directory() {
        let dir = temp_dir("ok");
        fs::write(dir.join("en.json"), r#"{"hud.treasury":"Treasury","brief.days":"{count, plural, one {# day} other {# days}}"}"#).unwrap();
        fs::write(dir.join("es.json"), r#"{"hud.treasury":"Tesoro","brief.days":"{count, plural, one {# día} other {# días}}"}"#).unwrap();
        let errs = check_dir(&dir).unwrap_err();
        assert!(errs.iter().any(|e| e.contains("en-XA.json")));
        build_dir(&dir).unwrap();
        let msg = check_dir(&dir).unwrap();
        assert!(msg.contains("i18n check ok"));
        // Stale pseudo-locale text is caught.
        let xa = fs::read_to_string(dir.join("en-XA.json"))
            .unwrap()
            .replace("Treeaasuury", "Tesoro");
        fs::write(dir.join("en-XA.json"), xa).unwrap();
        assert!(check_dir(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
