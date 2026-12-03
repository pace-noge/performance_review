use chrono::NaiveDate;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        goal_cycle_series::{GoalCycleSeriesRepository, GoalCycleSeriesSummary},
        goals::GoalWriteError as Error,
    },
    domain::goal_cycles::{CycleOccurrence, CycleSchedule},
};

use super::access::actor_scope;

pub struct PostgresGoalCycles {
    pool: PgPool,
}

impl PostgresGoalCycles {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Claims one due occurrence. The row lock and unique occurrence key allow
    /// multiple workers to run this job and safely resume after a restart.
    pub async fn generate_due_cycle(&self) -> Result<bool, Error> {
        let mut tx = self.pool.begin().await?;
        let Some(series) = sqlx::query_as::<_, CycleSeries>(
            "SELECT s.* FROM goal_cycle_series s JOIN companies c ON c.id=s.company_id
             WHERE c.active AND NOT s.paused AND s.next_start <= (now() AT TIME ZONE c.time_zone)::date + 1
             ORDER BY s.next_start,s.id LIMIT 1 FOR UPDATE OF s SKIP LOCKED",
        ).fetch_optional(&mut *tx).await? else { return Ok(false) };

        let schedule = series.schedule();
        let index = series.next_occurrence as u32;
        let current = schedule.occurrence(&series.name_template, index);
        if let Some(current) = current {
            let name = current.name.clone();
            if insert_occurrence(&mut tx, series.company_id, series.id, current).await? {
                if let Some(next) = schedule.occurrence(&series.name_template, index + 1) {
                    sqlx::query("UPDATE goal_cycle_series SET next_occurrence=next_occurrence+1,next_start=$2 WHERE id=$1")
                        .bind(series.id).bind(next.starts_on).execute(&mut *tx).await?;
                } else {
                    pause_failed_cycle(
                        &mut tx,
                        &series,
                        "The schedule cannot produce another valid cycle.",
                    )
                    .await?;
                }
            } else {
                pause_failed_cycle(
                    &mut tx,
                    &series,
                    &format!(
                        "A cycle named {name} is already active. Change the template and resume."
                    ),
                )
                .await?;
            }
        } else {
            pause_failed_cycle(
                &mut tx,
                &series,
                "The schedule cannot produce a valid cycle.",
            )
            .await?;
        }
        tx.commit().await?;
        Ok(true)
    }
}

#[derive(sqlx::FromRow)]
struct CycleSeries {
    pub id: Uuid,
    pub company_id: Uuid,
    pub anchor_start: NaiveDate,
    pub anchor_end: NaiveDate,
    pub months: i32,
    pub interval_days: i32,
    pub name_template: String,
    pub next_occurrence: i32,
}

impl CycleSeries {
    fn schedule(&self) -> CycleSchedule {
        CycleSchedule {
            starts_on: self.anchor_start,
            ends_on: self.anchor_end,
            months: self.months as u32,
            interval_days: self.interval_days as u32,
        }
    }
}

async fn insert_occurrence(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    series: Uuid,
    occurrence: CycleOccurrence,
) -> Result<bool, Error> {
    let count = sqlx::query(
        "INSERT INTO goal_cycles(id,company_id,series_id,name,starts_on,ends_on)
         VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING",
    )
    .bind(Uuid::new_v4())
    .bind(company)
    .bind(series)
    .bind(occurrence.name)
    .bind(occurrence.starts_on)
    .bind(occurrence.ends_on)
    .execute(&mut **tx)
    .await?
    .rows_affected();
    Ok(count == 1)
}

impl GoalCycleSeriesRepository for PostgresGoalCycles {
    async fn authorize_cycle_series(&self, actor: &CompanyContext) -> Result<(), Error> {
        if !actor.policy.can_manage_company() {
            return Err(Error::Forbidden);
        }
        actor_scope(&self.pool, actor).await?;
        Ok(())
    }

    async fn cycle_series(
        &self,
        actor: &CompanyContext,
    ) -> Result<Vec<GoalCycleSeriesSummary>, Error> {
        self.authorize_cycle_series(actor).await?;
        let rows = sqlx::query_as::<_, (Uuid, String, NaiveDate, bool, Option<String>)>(
            "SELECT id,name_template,next_start,paused,error FROM goal_cycle_series
             WHERE company_id=$1 ORDER BY anchor_start DESC,id",
        )
        .bind(actor.company_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, name_template, next_start, paused, error)| GoalCycleSeriesSummary {
                    id,
                    name_template,
                    next_start,
                    paused,
                    error,
                },
            )
            .collect())
    }

    async fn create_cycle_series(
        &self,
        actor: &CompanyContext,
        schedule: CycleSchedule,
        template: String,
    ) -> Result<(), Error> {
        self.authorize_cycle_series(actor).await?;
        let mut preview = schedule
            .preview(&template, 0, 4)
            .ok_or(Error::Invalid)?
            .into_iter();
        let initial = preview.next().ok_or(Error::Invalid)?;
        let next = preview.next().ok_or(Error::Invalid)?.starts_on;
        let company = actor.company_id;
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO goal_cycle_series(id,company_id,anchor_start,anchor_end,months,interval_days,name_template,next_start)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id).bind(company).bind(schedule.starts_on).bind(schedule.ends_on)
            .bind(schedule.months as i32).bind(schedule.interval_days as i32).bind(template.trim()).bind(next)
            .execute(&mut *tx).await?;
        if !insert_occurrence(&mut tx, company, id, initial).await? {
            return Err(Error::Invalid);
        }
        tx.commit().await?;
        Ok(())
    }

    async fn update_cycle_series(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        template: String,
        paused: bool,
    ) -> Result<(), Error> {
        self.authorize_cycle_series(actor).await?;
        let mut tx = self.pool.begin().await?;
        let series = sqlx::query_as::<_, CycleSeries>(
            "SELECT * FROM goal_cycle_series WHERE company_id=$1 AND id=$2 FOR UPDATE",
        )
        .bind(actor.company_id)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
        if (template != series.name_template || !paused)
            && series
                .schedule()
                .preview(&template, series.next_occurrence as u32, 3)
                .is_none()
        {
            return Err(Error::Invalid);
        }
        sqlx::query("UPDATE goal_cycle_series SET name_template=$3,paused=$4,error=CASE WHEN $4 THEN error ELSE NULL END WHERE company_id=$1 AND id=$2")
            .bind(actor.company_id).bind(id).bind(template.trim()).bind(paused).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}

async fn pause_failed_cycle(
    tx: &mut Transaction<'_, Postgres>,
    series: &CycleSeries,
    message: &str,
) -> Result<(), Error> {
    sqlx::query("UPDATE goal_cycle_series SET paused=true,error=$2 WHERE id=$1")
        .bind(series.id)
        .bind(message)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
