use chrono::NaiveDate;
use rust_decimal::Decimal;

use super::goals::GoalPeriod;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthStatus {
    OnTrack,
    AtRisk,
    OffTrack,
}

impl HealthStatus {
    pub fn key(self) -> &'static str {
        match self {
            Self::OnTrack => "on_track",
            Self::AtRisk => "at_risk",
            Self::OffTrack => "off_track",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "on_track" => Some(Self::OnTrack),
            "at_risk" => Some(Self::AtRisk),
            "off_track" => Some(Self::OffTrack),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct HealthThresholds {
    pub on_track_gap: i16,
    pub at_risk_gap: i16,
}

impl HealthThresholds {
    pub fn valid(self) -> bool {
        self.on_track_gap >= 0 && self.on_track_gap < self.at_risk_gap && self.at_risk_gap <= 100
    }
}

pub struct GoalHealth {
    pub system_status: Option<HealthStatus>,
    pub owner_status: Option<HealthStatus>,
    pub expected_progress: Option<Decimal>,
    pub manual_only: bool,
}

pub fn active_health(
    period: GoalPeriod,
    today: NaiveDate,
    closed: bool,
    progress: Option<Decimal>,
    manual_only: bool,
    owner_status: Option<HealthStatus>,
    thresholds: HealthThresholds,
) -> Option<GoalHealth> {
    if closed || !period.includes(today) {
        return None;
    }
    let expected_progress = (!manual_only).then(|| {
        let duration = (period.end - period.start).num_days();
        if duration == 0 {
            Decimal::from(100)
        } else {
            Decimal::from((today - period.start).num_days() * 100) / Decimal::from(duration)
        }
    });
    let system_status = expected_progress.zip(progress).map(|(expected, actual)| {
        let gap = expected - actual;
        if gap <= Decimal::from(thresholds.on_track_gap) {
            HealthStatus::OnTrack
        } else if gap <= Decimal::from(thresholds.at_risk_gap) {
            HealthStatus::AtRisk
        } else {
            HealthStatus::OffTrack
        }
    });
    Some(GoalHealth {
        system_status,
        owner_status,
        expected_progress,
        manual_only,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_pace_from_approved_progress_and_preserves_manual_override() {
        use HealthStatus::*;
        let date = |day| NaiveDate::from_ymd_opt(2027, 1, day).unwrap();
        let period = GoalPeriod {
            start: date(1),
            end: date(21),
        };
        let thresholds = HealthThresholds {
            on_track_gap: 0,
            at_risk_gap: 25,
        };
        let health = |actual: Option<i32>, manual, status| {
            active_health(
                period,
                date(11),
                false,
                actual.map(Decimal::from),
                manual,
                status,
                thresholds,
            )
            .unwrap()
        };
        assert_eq!(
            health(Some(50_i32), false, Some(OffTrack)).owner_status,
            Some(OffTrack)
        );
        assert_eq!(health(Some(50), false, None).system_status, Some(OnTrack));
        assert_eq!(health(Some(25), false, None).system_status, Some(AtRisk));
        assert_eq!(health(Some(24), false, None).system_status, Some(OffTrack));
        assert_eq!(health(Some(0), true, None).system_status, None);
        assert_eq!(health(None, false, None).system_status, None);
    }
}
