use std::sync::LazyLock;
use uuid::Uuid;

use chrono::{Months, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

const HUNDRED: Decimal = Decimal::from_parts(100, 0, 0, false, 0);

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalType {
    Individual,
    Team,
    Organization,
    Company,
}

impl GoalType {
    pub fn can_align_to(self, parent: Self) -> bool {
        self < parent
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GoalPeriod {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl GoalPeriod {
    pub fn validate(self) -> Result<(), GoalError> {
        (self.start <= self.end)
            .then_some(())
            .ok_or(GoalError::InvalidPeriod)
    }

    pub fn contains(self, child: Self) -> bool {
        self.start <= child.start && child.end <= self.end
    }

    pub fn includes(self, day: NaiveDate) -> bool {
        self.start <= day && day <= self.end
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatFrequency {
    Custom,
    Daily,
    Monthly,
    Semiannual,
    Yearly,
}

impl RepeatFrequency {
    pub fn key(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Daily => "daily",
            Self::Monthly => "monthly",
            Self::Semiannual => "semiannual",
            Self::Yearly => "yearly",
        }
    }

    pub fn next_start(self, period: GoalPeriod) -> Result<NaiveDate, GoalError> {
        let after_end = period.end.succ_opt().ok_or(GoalError::InvalidPeriod)?;
        let boundary = match self {
            Self::Custom => Some(after_end),
            Self::Daily => period.start.succ_opt(),
            Self::Monthly => period.start.checked_add_months(Months::new(1)),
            Self::Semiannual => period.start.checked_add_months(Months::new(6)),
            Self::Yearly => period.start.checked_add_months(Months::new(12)),
        };
        if boundary != Some(after_end) || after_end <= period.start {
            return Err(GoalError::InvalidPeriod);
        }
        Ok(after_end)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Increase,
    Decrease,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DateDirection {
    OnOrBefore,
    OnOrAfter,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NumericKind {
    Number,
    Percentage,
    Rating { min: Decimal, max: Decimal },
    Currency { code: String },
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgressUpdateMethod {
    #[default]
    SetCurrentValue,
    AddChange,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Measurement {
    Numeric {
        kind: NumericKind,
        #[serde(default)]
        update_method: ProgressUpdateMethod,
        direction: Direction,
        baseline: Decimal,
        target: Decimal,
    },
    Boolean {
        target: bool,
    },
    Date {
        target: NaiveDate,
        direction: DateDirection,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum MeasureValue {
    Decimal(Decimal),
    Money { value: Decimal, currency: String },
    Boolean(bool),
    Date(NaiveDate),
}

impl MeasureValue {
    pub fn decimal(value: Decimal) -> Self {
        Self::Decimal(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GoalError {
    InvalidMeasurement,
    InvalidValue,
    InvalidPeriod,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Progress(Decimal);

impl Progress {
    pub const ZERO: Self = Self(Decimal::ZERO);

    pub fn new(percent: Decimal) -> Result<Self, GoalError> {
        if (Decimal::ZERO..=HUNDRED).contains(&percent) {
            Ok(Self(percent.round_dp(6)))
        } else {
            Err(GoalError::InvalidValue)
        }
    }

    pub fn percent(self) -> Decimal {
        self.0
    }
}

impl NumericKind {
    fn contains(&self, value: Decimal) -> bool {
        match self {
            Self::Percentage => (Decimal::ZERO..=HUNDRED).contains(&value),
            Self::Rating { min, max } => min < max && (*min..=*max).contains(&value),
            Self::Number | Self::Currency { .. } => true,
        }
    }

    fn value(&self, current: &MeasureValue) -> Result<Decimal, GoalError> {
        let value = match (self, current) {
            (Self::Currency { code }, MeasureValue::Money { value, currency })
                if code == currency =>
            {
                *value
            }
            (
                Self::Number | Self::Percentage | Self::Rating { .. },
                MeasureValue::Decimal(value),
            ) => *value,
            _ => return Err(GoalError::InvalidValue),
        };
        self.contains(value)
            .then_some(value)
            .ok_or(GoalError::InvalidValue)
    }
}

impl Measurement {
    pub fn update_method(&self) -> ProgressUpdateMethod {
        match self {
            Self::Numeric { update_method, .. } => *update_method,
            _ => ProgressUpdateMethod::SetCurrentValue,
        }
    }

    pub fn resolve_update(
        &self,
        previous: Option<&MeasureValue>,
        entered: &MeasureValue,
    ) -> Result<MeasureValue, GoalError> {
        let Self::Numeric {
            kind,
            baseline,
            update_method: ProgressUpdateMethod::AddChange,
            ..
        } = self
        else {
            return Ok(entered.clone());
        };
        let previous = previous
            .map(|value| kind.value(value))
            .transpose()?
            .unwrap_or(*baseline);
        let total = previous
            .checked_add(kind.value(entered)?)
            .ok_or(GoalError::InvalidValue)?;
        Ok(match kind {
            NumericKind::Number => MeasureValue::Decimal(total),
            NumericKind::Currency { code } => MeasureValue::Money {
                value: total,
                currency: code.clone(),
            },
            _ => return Err(GoalError::InvalidMeasurement),
        })
    }

    pub fn validate(&self) -> Result<(), GoalError> {
        let Self::Numeric {
            kind,
            direction,
            baseline,
            target,
            update_method,
        } = self
        else {
            return Ok(());
        };
        let valid_direction = match direction {
            Direction::Increase => target > baseline,
            Direction::Decrease => target < baseline,
        };
        if (*update_method == ProgressUpdateMethod::AddChange
            && !matches!(kind, NumericKind::Number | NumericKind::Currency { .. }))
            || !valid_direction
            || !kind.contains(*baseline)
            || !kind.contains(*target)
            || target.checked_sub(*baseline).is_none()
        {
            return Err(GoalError::InvalidMeasurement);
        }
        if let NumericKind::Currency { code } = kind {
            static CURRENCIES: LazyLock<Vec<String>> = LazyLock::new(|| {
                serde_json::from_str(include_str!("../../web/src/data/currency-codes.json"))
                    .expect("bundled ISO currency list must be valid JSON")
            });
            if CURRENCIES.binary_search(code).is_err() {
                return Err(GoalError::InvalidMeasurement);
            }
        }
        Ok(())
    }
}

pub fn measure_progress(
    definition: &Measurement,
    current: &MeasureValue,
) -> Result<Progress, GoalError> {
    definition.validate()?;
    let complete = |yes| {
        Ok(if yes {
            Progress(HUNDRED)
        } else {
            Progress::ZERO
        })
    };
    match (definition, current) {
        (
            Measurement::Numeric {
                kind,
                baseline,
                target,
                ..
            },
            _,
        ) => {
            let current = kind.value(current)?;
            if current < *baseline.min(target) || current > *baseline.max(target) {
                return complete((target > baseline) == (current > *target));
            }
            let delta = current
                .checked_sub(*baseline)
                .ok_or(GoalError::InvalidValue)?;
            let range = *target - *baseline;
            Progress::new((delta / range) * HUNDRED)
        }
        (Measurement::Boolean { target }, MeasureValue::Boolean(value)) => {
            complete(target == value)
        }
        (Measurement::Date { target, direction }, MeasureValue::Date(value)) => {
            complete(match direction {
                DateDirection::OnOrBefore => value <= target,
                DateDirection::OnOrAfter => value >= target,
            })
        }
        _ => Err(GoalError::InvalidValue),
    }
}

pub fn equal_progress(contributors: &[Progress]) -> Option<Progress> {
    if contributors.is_empty() {
        return None;
    }
    let sum: Decimal = contributors.iter().map(|value| value.percent()).sum();
    Progress::new(sum / Decimal::from(contributors.len())).ok()
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Alignment {
    pub parent_goal_id: Uuid,
    pub parent_result_id: Option<Uuid>,
}
