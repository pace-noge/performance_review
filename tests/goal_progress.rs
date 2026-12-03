use chrono::NaiveDate;
use employee_performance::domain::goals::{
    DateDirection, Direction, GoalError, MeasureValue, Measurement, NumericKind, Progress,
    equal_progress, measure_progress,
};
use rust_decimal::Decimal;

fn decimal(value: i64) -> Decimal {
    Decimal::from(value)
}

fn numeric(kind: NumericKind, direction: Direction, baseline: i64, target: i64) -> Measurement {
    Measurement::Numeric {
        update_method: Default::default(),
        kind,
        direction,
        baseline: decimal(baseline),
        target: decimal(target),
    }
}

#[test]
fn measures_direction_and_bounds_rollup_without_changing_actuals() {
    for (definition, current) in [
        (numeric(NumericKind::Number, Direction::Decrease, 10, 4), 6),
        (
            numeric(NumericKind::Percentage, Direction::Increase, 75, 90),
            85,
        ),
    ] {
        let progress =
            measure_progress(&definition, &MeasureValue::decimal(decimal(current))).unwrap();
        assert_eq!(progress.percent().round_dp(2), Decimal::new(6667, 2));
    }
    let definition = numeric(NumericKind::Number, Direction::Increase, 3, 9);
    assert_eq!(
        measure_progress(&definition, &MeasureValue::decimal(decimal(1)))
            .unwrap()
            .percent(),
        Decimal::ZERO
    );
    assert_eq!(
        measure_progress(&definition, &MeasureValue::decimal(decimal(12)))
            .unwrap()
            .percent(),
        decimal(100)
    );
}

#[test]
fn validates_scale_currency_direction_and_value_type() {
    let definitions = [
        numeric(NumericKind::Number, Direction::Increase, 10, 4),
        numeric(NumericKind::Number, Direction::Increase, 10, 10),
        numeric(NumericKind::Percentage, Direction::Increase, 20, 150),
        numeric(
            NumericKind::Rating {
                min: decimal(1),
                max: decimal(5),
            },
            Direction::Increase,
            0,
            3,
        ),
        numeric(
            NumericKind::Currency { code: "ZZZ".into() },
            Direction::Increase,
            3,
            5,
        ),
    ];
    for definition in definitions {
        assert_eq!(definition.validate(), Err(GoalError::InvalidMeasurement));
    }
    let currency = numeric(
        NumericKind::Currency { code: "IDR".into() },
        Direction::Increase,
        100,
        200,
    );
    assert_eq!(
        measure_progress(
            &currency,
            &MeasureValue::Money {
                value: decimal(150),
                currency: "USD".into()
            }
        ),
        Err(GoalError::InvalidValue)
    );
    assert_eq!(
        measure_progress(
            &currency,
            &MeasureValue::Money {
                value: decimal(150),
                currency: "IDR".into()
            }
        )
        .unwrap()
        .percent(),
        decimal(50)
    );
    let rating = numeric(
        NumericKind::Rating {
            min: decimal(1),
            max: decimal(5),
        },
        Direction::Increase,
        1,
        5,
    );
    assert_eq!(
        measure_progress(&rating, &MeasureValue::decimal(decimal(6))),
        Err(GoalError::InvalidValue)
    );
}

#[test]
fn boolean_and_date_targets_are_binary() {
    let date = NaiveDate::from_ymd_opt(2027, 1, 15).unwrap();
    let earlier = date.pred_opt().unwrap();
    let later = date.succ_opt().unwrap();
    for (definition, value, expected) in [
        (
            Measurement::Boolean { target: false },
            MeasureValue::Boolean(false),
            100,
        ),
        (
            Measurement::Boolean { target: false },
            MeasureValue::Boolean(true),
            0,
        ),
        (
            Measurement::Date {
                target: date,
                direction: DateDirection::OnOrBefore,
            },
            MeasureValue::Date(earlier),
            100,
        ),
        (
            Measurement::Date {
                target: date,
                direction: DateDirection::OnOrAfter,
            },
            MeasureValue::Date(earlier),
            0,
        ),
        (
            Measurement::Date {
                target: date,
                direction: DateDirection::OnOrAfter,
            },
            MeasureValue::Date(later),
            100,
        ),
    ] {
        assert_eq!(
            measure_progress(&definition, &value).unwrap().percent(),
            decimal(expected)
        );
    }
}

#[test]
fn rollup_key_result_counts_once_regardless_of_its_child_count() {
    let progress = |value| Progress::new(decimal(value)).unwrap();
    let result = equal_progress(&[progress(40), progress(60)]).unwrap();
    assert_eq!(result, progress(50));
    assert_eq!(
        equal_progress(&[progress(80), result, progress(20)]),
        Some(progress(50))
    );
    assert_eq!(equal_progress(&[]), None);
}

#[test]
fn delta_updates_start_from_baseline_and_apply_signed_changes() {
    use employee_performance::domain::goals::ProgressUpdateMethod;
    let measurement = Measurement::Numeric {
        kind: NumericKind::Number,
        update_method: ProgressUpdateMethod::AddChange,
        direction: Direction::Increase,
        baseline: Decimal::from(20),
        target: Decimal::from(40),
    };
    let first = measurement
        .resolve_update(None, &MeasureValue::decimal(Decimal::from(5)))
        .unwrap();
    assert_eq!(first, MeasureValue::decimal(Decimal::from(25)));
    let second = measurement
        .resolve_update(Some(&first), &MeasureValue::decimal(Decimal::from(-2)))
        .unwrap();
    assert_eq!(second, MeasureValue::decimal(Decimal::from(23)));
}

#[test]
fn currency_deltas_require_the_measurements_currency() {
    use employee_performance::domain::goals::ProgressUpdateMethod;
    let measurement = Measurement::Numeric {
        kind: NumericKind::Currency { code: "USD".into() },
        update_method: ProgressUpdateMethod::AddChange,
        direction: Direction::Decrease,
        baseline: Decimal::from(500),
        target: Decimal::from(400),
    };
    let money = |amount, currency: &str| MeasureValue::Money {
        value: Decimal::from(amount),
        currency: currency.into(),
    };
    assert_eq!(
        measurement
            .resolve_update(None, &money(-40, "USD"))
            .unwrap(),
        money(460, "USD")
    );
    assert!(
        measurement
            .resolve_update(None, &money(-40, "EUR"))
            .is_err()
    );
}
