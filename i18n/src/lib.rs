//! Bundled and operator-defined translations.

use serde_json::Value;
use std::collections::BTreeMap;

pub type Dictionary = BTreeMap<String, String>;

pub fn bundled(language: &str) -> Dictionary {
    let source = if language == "ar" {
        include_str!("../ar.json")
    } else {
        include_str!("../en.json")
    };
    serde_json::from_str(source).expect("Invalid translation file")
}

pub struct Locale {
    pub code: String,
    pub rtl: bool,
    pub indic: bool,
    pub date_format: String,
    pub words: Dictionary,
}

impl Locale {
    pub fn new(code: &str, languages: &Value, appearance: &Value) -> Self {
        let code = if code.is_empty() { "en" } else { code };
        let custom = &languages[code];
        let mut words = bundled(code);
        if let Some(overrides) = custom["strings"].as_object() {
            for (key, value) in overrides {
                if let Some(value) = value.as_str().filter(|v| !v.is_empty()) {
                    words.insert(key.clone(), value.into());
                }
            }
        }
        Self {
            code: code.into(),
            rtl: custom["rtl"].as_bool().unwrap_or(code == "ar"),
            indic: match appearance["digits"].as_str() {
                Some("indic") => true,
                Some("western") => false,
                _ => code == "ar",
            },
            date_format: appearance["date_format"]
                .as_str()
                .filter(|v| *v != "local")
                .unwrap_or(if code == "ar" { "dmy" } else { "mdy" })
                .into(),
            words,
        }
    }
    pub fn t(&self, key: &str) -> String {
        self.words
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.replace('_', " "))
    }
    pub fn name(&self, pair: &Value) -> String {
        if let Some(s) = pair.as_str() {
            return s.into();
        }
        [self.code.as_str(), "en", "ar"]
            .into_iter()
            .find_map(|code| pair[code].as_str().filter(|s| !s.is_empty()))
            .unwrap_or_default()
            .into()
    }
    pub fn digits(&self, value: impl ToString) -> String {
        let text = value.to_string();
        if !self.indic {
            return text;
        }
        text.chars()
            .map(|c| {
                if c.is_ascii_digit() {
                    char::from_u32(c as u32 - 48 + 0x660).unwrap_or(c)
                } else {
                    c
                }
            })
            .collect()
    }
    pub fn date(&self, iso: &str) -> String {
        let parts = iso.split('-').collect::<Vec<_>>();
        if parts.len() != 3 {
            return self.digits(iso);
        }
        let formatted = match self.date_format.as_str() {
            "dmy" => format!("{}/{}/{}", parts[2], parts[1], parts[0]),
            "mdy" => format!("{}/{}/{}", parts[1], parts[2], parts[0]),
            _ => iso.to_owned(),
        };
        self.digits(formatted)
    }
    pub fn amount(&self, minor: i64, decimals: u8) -> String {
        let scale = 10_u64.pow(decimals.min(6) as u32);
        let whole = (minor.unsigned_abs() / scale).to_string();
        let mut text = if minor < 0 {
            "−".to_string()
        } else {
            String::new()
        };
        for (index, digit) in whole.chars().enumerate() {
            if index > 0 && (whole.len() - index).is_multiple_of(3) {
                text.push(if self.indic { '٬' } else { ',' });
            }
            text.push(digit);
        }
        if decimals > 0 {
            text.push(if self.indic { '٫' } else { '.' });
            text.push_str(&format!(
                "{:0width$}",
                minor.unsigned_abs() % scale,
                width = decimals.min(6) as usize
            ));
        }
        self.digits(text)
    }
    pub fn money(&self, minor: i64, currency: &Value) -> String {
        let value = self.amount(minor, currency["decimals"].as_u64().unwrap_or(2) as u8);
        let symbol = currency["symbol"]
            .as_str()
            .or_else(|| currency["code"].as_str())
            .unwrap_or("");
        if currency["position"] == "after" {
            format!("\u{2066}{value}\u{2069}\u{a0}\u{2068}{symbol}\u{2069}")
        } else {
            format!("\u{2068}{symbol}\u{2069}\u{2066}{value}\u{2069}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn translations_are_complete_and_overridable() {
        let en = bundled("en");
        let ar = bundled("ar");
        assert!(en.keys().eq(ar.keys()));
        assert!(ar.values().all(|v| !v.is_empty()));
        let custom = Locale::new(
            "ku",
            &json!({"ku":{"rtl":true,"strings":{"save":"پاشەکەوت"}}}),
            &Value::Null,
        );
        assert_eq!(custom.t("save"), "پاشەکەوت");
        assert!(custom.rtl);
        assert_eq!(custom.t("delete"), "Delete");
    }
    #[test]
    fn mixed_script_formatting() {
        let locale = Locale::new("ar", &Value::Null, &Value::Null);
        assert_eq!(locale.amount(250045, 2), "٢٬٥٠٠٫٤٥");
        assert_eq!(locale.date("2026-01-31"), "٣١/٠١/٢٠٢٦");
        assert!(
            locale
                .money(10, &json!({"symbol":"د.ع","position":"after","decimals":0}))
                .contains("١٠")
        );
    }
}
