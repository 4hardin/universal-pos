use pos_shared::Currency;

/// Parse a localized amount into integer minor units, rounding halves away from zero.
pub fn parse_amount(text: &str, decimals: u8) -> Option<i64> {
    if decimals > 6 {
        return None;
    }
    let mut clean = String::new();
    for c in text.trim().chars() {
        match c {
            '٠'..='٩' => clean.push((b'0' + (c as u32 - 0x660) as u8) as char),
            '۰'..='۹' => clean.push((b'0' + (c as u32 - 0x6f0) as u8) as char),
            '٫' => clean.push('.'),
            ',' | '٬' | ' ' | '\u{00a0}' => continue,
            '0'..='9' | '-' | '.' => clean.push(c),
            _ => return None,
        }
    }
    let negative = clean.starts_with('-');
    let value = clean.strip_prefix('-').unwrap_or(&clean);
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty() && fraction.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let mut scaled = if whole.is_empty() {
        0
    } else {
        whole.parse::<i64>().ok()?
    };
    for i in 0..decimals as usize {
        scaled = scaled.checked_mul(10)?.checked_add(i64::from(
            fraction.as_bytes().get(i).copied().unwrap_or(b'0') - b'0',
        ))?;
    }
    if fraction
        .as_bytes()
        .get(decimals as usize)
        .is_some_and(|d| *d >= b'5')
    {
        scaled = scaled.checked_add(1)?;
    }
    Some(if negative { -scaled } else { scaled })
}

pub fn amount_input(minor: i64, decimals: u8) -> String {
    if decimals == 0 {
        return minor.to_string();
    }
    let scale = 10_u64.pow(decimals.min(6) as u32);
    let abs = minor.unsigned_abs();
    format!(
        "{}{}.{:0width$}",
        if minor < 0 { "-" } else { "" },
        abs / scale,
        abs % scale,
        width = decimals.min(6) as usize
    )
}

/// Non-negative integer division with ties rounded up. Intermediate values use i128.
pub fn round_ratio(value: i128, divisor: i128) -> Option<i64> {
    if divisor <= 0 || value < 0 {
        return None;
    }
    i64::try_from(value.checked_add(divisor / 2)? / divisor).ok()
}

/// Rates are millionths of a quoted unit per base unit.
pub fn convert(amount: i64, from: &Currency, to: &Currency) -> Option<i64> {
    if from.code == to.code && from.decimals == to.decimals {
        return Some(amount);
    }
    if from.decimals > 6 || to.decimals > 6 || from.rate <= 0 || to.rate <= 0 {
        return None;
    }
    let numerator = i128::from(amount)
        .checked_mul(i128::from(to.rate))?
        .checked_mul(10_i128.pow(to.decimals as u32))?;
    let denominator = i128::from(from.rate) * 10_i128.pow(from.decimals as u32);
    round_ratio(numerator, denominator)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn currency_rounding_and_local_input() {
        assert_eq!(parse_amount("12.345", 2), Some(1235));
        assert_eq!(parse_amount("١٬٩٩٩٫٥", 0), Some(2000));
        assert_eq!(parse_amount("−2", 0), None);
        assert_eq!(parse_amount("-12.5", 0), Some(-13));
        assert_eq!(parse_amount("1.2.3", 2), None);
        assert_eq!(amount_input(110, 3), "0.110");
        let one = Currency {
            code: "USD".into(),
            rate: 1_000_000,
            decimals: 2,
            ..Default::default()
        };
        let two = Currency {
            code: "IQD".into(),
            rate: 1_310_000_000,
            decimals: 0,
            ..Default::default()
        };
        assert_eq!(convert(250, &one, &two), Some(3275));
        assert_eq!(convert(3275, &two, &one), Some(250));
    }
}
