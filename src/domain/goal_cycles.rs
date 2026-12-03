use chrono::{Datelike, Days, Months, NaiveDate};

#[derive(Clone, Copy)]
pub struct CycleSchedule {
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub months: u32,
    pub interval_days: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CycleOccurrence {
    pub name: String,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
}

impl CycleSchedule {
    pub fn occurrence(self, template: &str, index: u32) -> Option<CycleOccurrence> {
        if self.ends_on < self.starts_on || template.chars().count() > 240 {
            return None;
        }
        let shift = |date: NaiveDate, index: u32| match (self.months, self.interval_days) {
            (0, 1..=3650) => {
                date.checked_add_days(Days::new(u64::from(self.interval_days) * u64::from(index)))
            }
            (1 | 3 | 6 | 12, 0) => {
                date.checked_add_months(Months::new(self.months.checked_mul(index)?))
            }
            _ => None,
        };
        // Shift the exclusive end so a full calendar month stays a full month.
        let end = self.ends_on.succ_opt()?;
        let starts_on = shift(self.starts_on, index)?;
        let ends_on = if end.day() == 1 {
            shift(end, index)?.pred_opt()?
        } else {
            shift(self.ends_on, index)?
        };
        if ends_on < starts_on
            || shift(self.starts_on, index.checked_add(1)?)? <= ends_on
            || !(1..=9999).contains(&starts_on.year())
            || !(1..=9999).contains(&ends_on.year())
        {
            return None;
        }
        Some(CycleOccurrence {
            name: render_name(template, starts_on, ends_on)?,
            starts_on,
            ends_on,
        })
    }

    pub fn preview(self, template: &str, first: u32, count: u32) -> Option<Vec<CycleOccurrence>> {
        let rows = (first..first.checked_add(count)?)
            .map(|index| self.occurrence(template, index))
            .collect::<Option<Vec<_>>>()?;
        let mut names = std::collections::HashSet::new();
        rows.iter()
            .all(|row| names.insert(row.name.to_lowercase()))
            .then_some(rows)
    }
}

fn render_name(mut rest: &str, start: NaiveDate, end: NaiveDate) -> Option<String> {
    let mut name = String::new();
    while let Some((literal, token)) = rest.split_once('{') {
        if literal.contains('}') {
            return None;
        }
        name.push_str(literal);
        let (token, tail) = token.split_once('}')?;
        let (date, field) = if let Some(field) = token.strip_prefix("start_") {
            (start, field)
        } else {
            (end, token.strip_prefix("end_")?)
        };
        let value = match field {
            "date" => date.format("%Y-%m-%d").to_string(),
            "month" => date.format("%B").to_string(),
            "year" => date.format("%Y").to_string(),
            "quarter" => (date.month0() / 3 + 1).to_string(),
            "half" => (date.month0() / 6 + 1).to_string(),
            _ => return None,
        };
        name.push_str(&value);
        rest = tail;
    }
    if rest.contains('}') {
        return None;
    }
    name.push_str(rest);
    let name = name.trim();
    (1..=120)
        .contains(&name.chars().count())
        .then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monthly_series_keeps_full_months_and_formats_tokens() {
        let schedule = CycleSchedule {
            starts_on: NaiveDate::from_ymd_opt(2028, 1, 1).unwrap(),
            ends_on: NaiveDate::from_ymd_opt(2028, 1, 31).unwrap(),
            months: 1,
            interval_days: 0,
        };
        let rows = schedule
            .preview("{start_month} {start_year} · {end_date}", 0, 3)
            .unwrap();
        assert_eq!(rows[1].name, "February 2028 · 2028-02-29");
        assert_eq!(rows[2].name, "March 2028 · 2028-03-31");
        assert!(schedule.preview("{unknown}", 0, 3).is_none());
        assert!(schedule.preview("{start_year}", 0, 3).is_none());
    }
}
