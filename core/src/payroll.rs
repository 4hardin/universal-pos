use crate::round_ratio;
use chrono::{Datelike, NaiveDate};
use pos_shared::{Pay, Reward, Salary, Workday};

type Calculation<T> = Result<T, &'static str>;

pub fn date(value: &str) -> Calculation<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .filter(|d| (1900..=2200).contains(&d.year()) && d.to_string() == value)
        .ok_or("date_invalid")
}

pub fn period(from: &str, to: &str) -> Calculation<(NaiveDate, NaiveDate)> {
    let (a, b) = (date(from)?, date(to)?);
    if !(0..=365).contains(&(b - a).num_days()) {
        return Err("period_invalid");
    }
    Ok((a, b))
}

pub fn overtime(day: &Workday, standard: i64) -> i64 {
    let limit = if day.scheduled > 0 {
        day.scheduled
    } else {
        standard
    };
    (day.minutes - limit).max(0)
}

fn month_length(day: NaiveDate) -> i64 {
    let next = day.with_day(1).unwrap() + chrono::Days::new(32);
    next.with_day(1).unwrap().pred_opt().unwrap().day().into()
}

fn prorate(amount: i64, units: i64, base: i64) -> Calculation<i64> {
    round_ratio(i128::from(amount) * i128::from(units), i128::from(base)).ok_or("amount_invalid")
}

fn accumulate(value: &mut i64, addition: i64) -> Calculation<()> {
    *value = value
        .checked_add(addition)
        .filter(|v| v.unsigned_abs() <= 9_000_000_000_000_000)
        .ok_or("amount_invalid")?;
    Ok(())
}

pub fn total_pay(values: impl IntoIterator<Item = Pay>) -> Calculation<Pay> {
    let mut total = Pay::default();
    for value in values {
        accumulate(&mut total.regular, value.regular)?;
        accumulate(&mut total.overtime, value.overtime)?;
        accumulate(&mut total.overtime_minutes, value.overtime_minutes)?;
        accumulate(&mut total.minutes, value.minutes)?;
        accumulate(&mut total.days, value.days)?;
        accumulate(&mut total.late, value.late)?;
        accumulate(&mut total.absences, value.absences)?;
        accumulate(&mut total.bonus, value.bonus)?;
        accumulate(&mut total.commission, value.commission)?;
        accumulate(&mut total.deduction, value.deduction)?;
        accumulate(&mut total.gross, value.gross)?;
        accumulate(&mut total.net, value.net)?;
    }
    Ok(total)
}

/// The caller supplies only employed days. Calendar-day cumulative differences
/// guarantee that monthly proration still sums to the exact monthly salary.
pub fn payroll(
    work: &[Workday],
    salaries: &[Salary],
    rewards: &[Reward],
    standard: i64,
    overtime_bps: i64,
) -> Calculation<Pay> {
    if !(1..=1440).contains(&standard) || !(0..=100_000).contains(&overtime_bps) {
        return Err("invalid");
    }
    let mut pay = Pay::default();
    for day in work {
        let day_date = date(&day.date)?;
        if !(0..=1500).contains(&day.minutes) || !(0..=1500).contains(&day.scheduled) {
            return Err("invalid");
        }
        let extra = overtime(day, standard);
        pay.minutes += day.minutes;
        pay.days += i64::from(day.minutes > 0);
        pay.absences += i64::from(day.absent);
        pay.late += day.late;
        pay.overtime_minutes += extra;
        let Some(salary) = salaries
            .iter()
            .filter(|s| s.effective <= day.date)
            .max_by_key(|s| &s.effective)
        else {
            continue;
        };
        let amount = salary.amount;
        let (normal, unit_minutes) = match salary.frequency.as_str() {
            "hourly" => (prorate(amount, day.minutes - extra, 60)?, 60),
            "daily" => (if day.minutes > 0 { amount } else { 0 }, standard),
            "monthly" => {
                let len = month_length(day_date);
                let index = i64::from(day_date.day());
                (
                    prorate(amount, index, len)? - prorate(amount, index - 1, len)?,
                    len * standard,
                )
            }
            _ => return Err("invalid"),
        };
        accumulate(&mut pay.regular, normal)?;
        accumulate(
            &mut pay.overtime,
            prorate(amount, extra * overtime_bps, unit_minutes * 10000)?,
        )?;
    }
    for reward in rewards {
        match reward.kind.as_str() {
            "bonus" => accumulate(&mut pay.bonus, reward.amount)?,
            "commission" => accumulate(&mut pay.commission, reward.amount)?,
            "deduction" => accumulate(&mut pay.deduction, reward.amount)?,
            "note" => (),
            _ => return Err("invalid"),
        }
    }
    for n in [pay.regular, pay.overtime, pay.bonus, pay.commission] {
        accumulate(&mut pay.gross, n)?;
    }
    pay.net = pay.gross - pay.deduction;
    Ok(pay)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn salary(frequency: &str, amount: i64) -> Salary {
        Salary {
            effective: "2024-01-01".into(),
            frequency: frequency.into(),
            amount,
        }
    }
    #[test]
    fn full_leap_month_and_salary_change() {
        let days = (1..=29)
            .map(|n| Workday {
                date: format!("2024-02-{n:02}"),
                minutes: 480,
                ..Default::default()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            payroll(&days, &[salary("monthly", 101_005)], &[], 480, 15000)
                .unwrap()
                .net,
            101_005
        );
        let raise = Salary {
            effective: "2024-02-15".into(),
            ..salary("daily", 200)
        };
        assert_eq!(
            payroll(&days, &[salary("daily", 100), raise], &[], 480, 15000)
                .unwrap()
                .gross,
            4400
        );
    }
    #[test]
    fn includes_overtime_commissions_and_deductions() {
        let days = [Workday {
            date: "2024-04-01".into(),
            minutes: 540,
            scheduled: 480,
            late: 6,
            absent: false,
        }];
        let rewards =
            [("bonus", 20), ("commission", 10), ("deduction", 15)].map(|(kind, amount)| Reward {
                day: "2024-04-01".into(),
                amount,
                kind: kind.into(),
                reason: "Test".into(),
            });
        let pay = payroll(&days, &[salary("hourly", 100)], &rewards, 480, 15000).unwrap();
        assert_eq!(
            (pay.regular, pay.overtime, pay.gross, pay.net),
            (800, 150, 980, 965)
        );
    }
}
