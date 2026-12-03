use chrono::NaiveDate;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressMode {
    #[default]
    LatestValue,
    Accumulate,
}

impl ProgressMode {
    pub const fn key(self) -> &'static str {
        match self {
            Self::LatestValue => "latest_value",
            Self::Accumulate => "accumulate",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "latest_value" => Some(Self::LatestValue),
            "accumulate" => Some(Self::Accumulate),
            _ => None,
        }
    }
}

pub fn valid_date(
    effective: NaiveDate,
    start: NaiveDate,
    end: NaiveDate,
    today: NaiveDate,
) -> bool {
    start <= effective && effective <= end && effective <= today
}
