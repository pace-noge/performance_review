//! Enable scoring on an imported tracking-only Goal without replacing its history.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::goals::{GoalDefinition, GoalWriteError as Error},
    domain::goals::{MeasureValue, Measurement, NumericKind, measure_progress},
};

use super::{ensure_open, refresh_ancestors};

#[derive(sqlx::FromRow)]
struct TrackingResult {
    approved_version: i64,
    definition: Json<GoalDefinition>,
    result_id: Uuid,
    measurement: Option<Json<Measurement>>,
    current_value: Option<Json<MeasureValue>>,
}

pub(in crate::infrastructure) async fn enable_scoring(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
    author: Uuid,
    today: NaiveDate,
    measurement: Measurement,
) -> Result<(), Error> {
    let TrackingResult {
        approved_version,
        definition: Json(mut definition),
        result_id,
        measurement: saved,
        current_value,
    } = sqlx::query_as(
        "SELECT g.approved_version,v.definition,r.id AS result_id,r.measurement,r.current_value
         FROM goals g JOIN goal_versions v ON (v.company_id,v.goal_id,v.version)=(g.company_id,g.id,g.approved_version)
         JOIN goal_key_results r ON (r.company_id,r.goal_id)=(g.company_id,g.id)
         WHERE g.company_id=$1 AND g.id=$2",
    )
    .bind(company)
    .bind(goal)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Error::NotFound)?;
    if let Some(Json(saved)) = saved {
        return if saved == measurement {
            Ok(())
        } else {
            Err(Error::VersionConflict)
        };
    }
    if definition.measurement.is_some() || definition.results.len() != 1 {
        return Err(Error::Invalid);
    }
    ensure_open(tx, company, goal).await?;
    let pending = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM goal_creation_requests
         WHERE company_id=$1 AND status='pending' AND workflow='goal_progress'
           AND definition->>'goal_id'=$2::uuid::text)",
    )
    .bind(company)
    .bind(goal)
    .fetch_one(&mut **tx)
    .await?;
    if pending {
        return Err(Error::CloseoutConflict);
    }

    // Only percentages add a new bound to the stored decimal actuals.
    if matches!(
        measurement,
        Measurement::Numeric {
            kind: NumericKind::Percentage,
            ..
        }
    ) {
        let (min, max): (Option<Decimal>, Option<Decimal>) = sqlx::query_as(
            "SELECT min(actual),max(actual) FROM (
                 SELECT (value->>'data')::numeric AS actual FROM goal_progress_updates
                 WHERE company_id=$1 AND goal_id=$2 AND key_result_id=$3
             ) history",
        )
        .bind(company)
        .bind(goal)
        .bind(result_id)
        .fetch_one(&mut **tx)
        .await?;
        for actual in [min, max].into_iter().flatten() {
            measure_progress(&measurement, &MeasureValue::Decimal(actual))
                .map_err(Error::Measurement)?;
        }
    }
    let progress = match current_value {
        Some(Json(actual)) => measure_progress(&measurement, &actual)
            .map_err(Error::Measurement)?
            .percent(),
        None => Decimal::ZERO,
    };

    sqlx::query(
        "UPDATE goal_key_results SET measurement=$4,manual_progress=$5,is_goal_measurement=true
         WHERE company_id=$1 AND goal_id=$2 AND id=$3",
    )
    .bind(company)
    .bind(goal)
    .bind(result_id)
    .bind(Json(&measurement))
    .bind(progress)
    .execute(&mut **tx)
    .await?;

    definition.measurement = Some(measurement);
    definition.results.clear();
    definition.updater_employee_ids = sqlx::query_scalar(
        "SELECT employee_id FROM goal_progress_updaters
         WHERE company_id=$1 AND goal_id=$2 AND key_result_id=$3 ORDER BY employee_id",
    )
    .bind(company)
    .bind(goal)
    .bind(result_id)
    .fetch_all(&mut **tx)
    .await?;

    persist_version(tx, company, goal, author, approved_version + 1, definition).await?;
    refresh_ancestors(tx, company, goal, today).await
}

async fn persist_version(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
    author: Uuid,
    next_version: i64,
    definition: GoalDefinition,
) -> Result<(), Error> {
    let cycle = definition.cycle_id;
    sqlx::query(
        "INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition)
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(company)
    .bind(goal)
    .bind(next_version)
    .bind(author)
    .bind(Json(definition))
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE goals SET approved_version=$3,cycle_id=$4 WHERE company_id=$1 AND id=$2")
        .bind(company)
        .bind(goal)
        .bind(next_version)
        .bind(cycle)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub(in crate::infrastructure) async fn assign_cycle(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
    author: Uuid,
    cycle: Uuid,
) -> Result<(), Error> {
    let (version, Json(mut definition), starts_on, ends_on): (i64, Json<GoalDefinition>, NaiveDate, NaiveDate) =
        sqlx::query_as(
            "SELECT g.approved_version,v.definition,g.starts_on,g.ends_on
             FROM goals g JOIN goal_versions v ON (v.company_id,v.goal_id,v.version)=(g.company_id,g.id,g.approved_version)
             WHERE g.company_id=$1 AND g.id=$2",
        )
        .bind(company)
        .bind(goal)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::NotFound)?;

    if definition.cycle_id == Some(cycle) {
        return Ok(());
    }
    ensure_open(tx, company, goal).await?;
    super::validate_cycle(
        tx,
        company,
        Some(cycle),
        crate::domain::goals::GoalPeriod {
            start: starts_on,
            end: ends_on,
        },
        false,
    )
    .await?;
    definition.cycle_id = Some(cycle);
    persist_version(tx, company, goal, author, version + 1, definition).await
}
