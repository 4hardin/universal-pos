use crate::{convert, round_ratio};
use pos_shared::{Bill, Cart, Currency, Item, Line, Reduction, Tax, Totals};

const MAX_TOTAL: i64 = 9_000_000_000_000_000;
type Calculation<T> = Result<T, &'static str>;

pub fn selling_price(item: &Item, base: &Currency, currency: &Currency) -> Calculation<i64> {
    if let Some(amount) = item.prices.get(&currency.code) {
        return Ok(*amount);
    }
    let amount = item.prices.get(&base.code).ok_or("price_required")?;
    convert(*amount, base, currency).ok_or("exchange_required")
}

pub fn line_from_item(id: i64, item: &Item, price: i64, tax: Tax) -> Line {
    Line {
        item: id,
        name: item.name.clone(),
        category: item.category,
        quantity: 1,
        price,
        track: item.track,
        tax: if tax.active { tax } else { Tax::default() },
        ..Default::default()
    }
}

fn ratio(value: i64, n: i64, d: i64) -> Calculation<i64> {
    round_ratio(i128::from(value) * i128::from(n), i128::from(d)).ok_or("amount_invalid")
}

fn reduction(rule: &Reduction, value: i64, count: i64) -> Calculation<i64> {
    if rule.amount < 0 {
        return Err("discount_invalid");
    }
    let amount = match rule.mode.as_str() {
        "" | "none" if rule.amount == 0 => 0,
        "percent" if rule.amount <= 10000 => ratio(value, rule.amount, 10000)?,
        "fixed" => rule.amount,
        "unit" => rule.amount.checked_mul(count).ok_or("amount_invalid")?,
        _ => return Err("discount_invalid"),
    };
    if amount > value {
        return Err("discount_invalid");
    }
    Ok(amount)
}

/// Largest remainder distribution, with line position as the deterministic tie breaker.
pub fn allocate(amount: i64, weights: &[i64]) -> Calculation<Vec<i64>> {
    if amount < 0 || weights.iter().any(|v| *v < 0) {
        return Err("amount_invalid");
    }
    if amount == 0 {
        return Ok(vec![0; weights.len()]);
    }
    let total: i128 = weights.iter().map(|v| i128::from(*v)).sum();
    if total == 0 {
        return Err("amount_invalid");
    }
    let mut parts = Vec::with_capacity(weights.len());
    let mut rest = amount;
    let mut remainders = Vec::with_capacity(weights.len());
    for (index, weight) in weights.iter().enumerate() {
        let numerator = i128::from(*weight) * i128::from(amount);
        let part = (numerator / total) as i64;
        rest -= part;
        parts.push(part);
        remainders.push((-(numerator % total), index));
    }
    remainders.sort_unstable();
    for &(_, index) in remainders.iter().take(rest as usize) {
        parts[index] += 1;
    }
    Ok(parts)
}

pub fn equal_shares(amount: i64, count: i64) -> Calculation<Vec<i64>> {
    if !(1..=100).contains(&count) {
        return Err("split_invalid");
    }
    allocate(amount, &vec![1; count as usize])
}

pub fn calculate(cart: &Cart) -> Calculation<Bill> {
    if cart.lines.len() > 400 {
        return Err("cart_limit");
    }
    let mut bill = Bill::default();
    let mut weights = Vec::with_capacity(cart.lines.len());
    let mut count = 0;
    let mut gross = 0_i64;
    for line in &cart.lines {
        if !(1..=1_000_000).contains(&line.quantity)
            || !(0..=9_000_000_000_000).contains(&line.price)
            || !(0..=10000).contains(&line.tax.bps)
        {
            return Err("amount_invalid");
        }
        let subtotal = line
            .price
            .checked_mul(line.quantity)
            .ok_or("amount_invalid")?;
        gross = gross
            .checked_add(subtotal)
            .filter(|n| *n <= MAX_TOTAL)
            .ok_or("amount_invalid")?;
        count += line.quantity;
        let discount = if let Some(carry) = line.carried {
            if carry.subtotal != subtotal || !(0..=subtotal).contains(&carry.discounts) {
                return Err("split_invalid");
            }
            carry.discounts
        } else {
            reduction(&line.discount, subtotal, line.quantity)?
        };
        weights.push(subtotal - discount);
    }
    let net: i64 = weights.iter().sum();
    let extra = reduction(&cart.discount, net, count)?;
    let shares = if cart.discount.mode == "unit" {
        cart.lines
            .iter()
            .map(|l| {
                cart.discount
                    .amount
                    .checked_mul(l.quantity)
                    .ok_or("amount_invalid")
            })
            .collect::<Calculation<Vec<_>>>()?
    } else {
        allocate(extra, &weights)?
    };
    for ((line, net), share) in cart.lines.iter().zip(weights).zip(shares) {
        if share > net {
            return Err("discount_invalid");
        }
        let subtotal = line.price * line.quantity;
        let taxed = net - share;
        let tax = if let Some(carry) = line.carried
            && share == 0
        {
            carry.tax
        } else if line.tax.inclusive {
            ratio(taxed, line.tax.bps, 10000 + line.tax.bps)?
        } else {
            ratio(taxed, line.tax.bps, 10000)?
        };
        if !(0..=taxed).contains(&tax) {
            return Err("amount_invalid");
        }
        let total = if line.tax.inclusive {
            taxed
        } else {
            taxed + tax
        };
        let result = Totals {
            subtotal,
            discounts: subtotal - taxed,
            tax,
            total,
        };
        bill.totals.subtotal += subtotal;
        bill.totals.discounts += result.discounts;
        bill.totals.tax += tax;
        bill.totals.total += total;
        bill.lines.push(result);
    }
    if bill.totals.total > MAX_TOTAL {
        return Err("amount_invalid");
    }
    Ok(bill)
}

fn carried_line(line: &Line, qty: i64, amounts: Totals) -> Line {
    Line {
        quantity: qty,
        carried: Some(amounts),
        discount: Reduction::default(),
        source: None,
        ..line.clone()
    }
}

pub fn merge_items(destination: &Cart, source: &Cart) -> Calculation<Vec<Line>> {
    if destination.currency != source.currency {
        return Err("currency_mismatch");
    }
    let mut result = Vec::new();
    for cart in [destination, source] {
        for (line, calculated) in cart.lines.iter().zip(calculate(cart)?.lines) {
            result.push(carried_line(line, line.quantity, calculated));
        }
    }
    if result.len() > 400 {
        return Err("cart_limit");
    }
    Ok(result)
}

pub fn split_items(cart: &Cart, quantities: &[i64]) -> Calculation<(Vec<Line>, Vec<Line>)> {
    if quantities.len() != cart.lines.len() {
        return Err("split_invalid");
    }
    let mut left = Vec::new();
    let mut moved = Vec::new();
    for ((line, totals), &qty) in cart
        .lines
        .iter()
        .zip(calculate(cart)?.lines)
        .zip(quantities)
    {
        if !(0..=line.quantity).contains(&qty) {
            return Err("split_invalid");
        }
        let subtotal = line.price * qty;
        let discounts = ratio(totals.discounts, qty, line.quantity)?;
        let net = totals.subtotal - totals.discounts;
        let tax = if net == 0 {
            0
        } else {
            ratio(totals.tax, subtotal - discounts, net)?
        };
        let total = subtotal - discounts + if line.tax.inclusive { 0 } else { tax };
        if qty > 0 {
            moved.push(carried_line(
                line,
                qty,
                Totals {
                    subtotal,
                    discounts,
                    tax,
                    total,
                },
            ));
        }
        if line.quantity > qty {
            left.push(carried_line(
                line,
                line.quantity - qty,
                Totals {
                    subtotal: totals.subtotal - subtotal,
                    discounts: totals.discounts - discounts,
                    tax: totals.tax - tax,
                    total: totals.total - total,
                },
            ));
        }
    }
    if left.is_empty() || moved.is_empty() {
        return Err("split_invalid");
    }
    Ok((left, moved))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cart() -> Cart {
        Cart {
            currency: 3,
            lines: vec![
                Line {
                    price: 101,
                    quantity: 3,
                    tax: Tax {
                        bps: 1000,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Line {
                    price: 110,
                    quantity: 1,
                    tax: Tax {
                        bps: 1000,
                        inclusive: true,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }
    #[test]
    fn discounts_precede_inclusive_and_exclusive_tax() {
        let mut cart = cart();
        assert_eq!(
            calculate(&cart).unwrap().totals,
            Totals {
                subtotal: 413,
                discounts: 0,
                tax: 40,
                total: 443
            }
        );
        cart.lines[0].discount = Reduction {
            mode: "unit".into(),
            amount: 1,
        };
        cart.discount = Reduction {
            mode: "percent".into(),
            amount: 1000,
        };
        assert_eq!(
            calculate(&cart).unwrap().totals,
            Totals {
                subtotal: 413,
                discounts: 44,
                tax: 36,
                total: 396
            }
        );
        cart.discount = Reduction {
            mode: "fixed".into(),
            amount: 500,
        };
        assert!(calculate(&cart).is_err());
    }
    #[test]
    fn splits_reconcile_down_to_the_last_unit() {
        assert_eq!(equal_shares(100, 3).unwrap(), vec![34, 33, 33]);
        let mut cart = cart();
        cart.discount = Reduction {
            mode: "fixed".into(),
            amount: 37,
        };
        let total = calculate(&cart).unwrap().totals;
        let (left, right) = split_items(&cart, &[1, 1]).unwrap();
        let first = Cart {
            currency: 3,
            lines: left,
            ..Default::default()
        };
        let second = Cart {
            currency: 3,
            lines: right,
            ..Default::default()
        };
        let merged = Cart {
            currency: 3,
            lines: merge_items(&first, &second).unwrap(),
            ..Default::default()
        };
        assert_eq!(calculate(&merged).unwrap().totals, total);
    }
}
