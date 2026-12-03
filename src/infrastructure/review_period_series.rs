use chrono::NaiveDate;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use super::review_cycles::{validate_policy_references, validate_references};
use crate::{
    application::{
        access::CompanyContext,
        review_period_series::{
            PreparedReviewSeries, ReviewPeriodSeries, ReviewPeriodSeriesRepository, invalid_repeat,
        },
        reviews::{ReviewError as Error, authorize},
    },
    domain::{
        review_cycles::{CycleDefaults, ReviewPeriodInput},
        review_period_recurrence::PeriodRepeat,
    },
};

async fn insert_occurrence(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    cycle: Uuid,
    series: Uuid,
    period: ReviewPeriodInput,
) -> Result<Option<Uuid>, Error> {
    let id = Uuid::new_v4();
    let changed = sqlx::query(
        "INSERT INTO review_periods(id,company_id,cycle_id,series_id,name,evaluation_start,evaluation_end,config)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT DO NOTHING",
    ).bind(id).bind(company).bind(cycle).bind(series).bind(period.name).bind(period.evaluation_start)
        .bind(period.evaluation_end).bind(Json(period.config)).execute(&mut **tx).await?;
    Ok((changed.rows_affected() == 1).then_some(id))
}

#[derive(sqlx::FromRow)]
struct SeriesRow {
    id: Uuid,
    company_id: Uuid,
    cycle_id: Uuid,
    anchor: Json<ReviewPeriodInput>,
    recurrence: Json<PeriodRepeat>,
    next_occurrence: i32,
    next_generation: NaiveDate,
    paused: bool,
    error: Option<String>,
}

pub struct PostgresReviewPeriodSeries {
    pool: PgPool,
}

impl PostgresReviewPeriodSeries {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn generate_due_review_period(&self) -> Result<bool, Error> {
        let mut tx = self.pool.begin().await?;
        let Some(series)=sqlx::query_as::<_,SeriesRow>(
            "SELECT s.* FROM review_period_series s JOIN companies c ON c.id=s.company_id
             WHERE c.active AND NOT s.paused AND s.next_generation<=(now() AT TIME ZONE c.time_zone)::date
             ORDER BY s.next_generation,s.id LIMIT 1 FOR UPDATE OF s SKIP LOCKED",
        ).fetch_optional(&mut *tx).await? else { return Ok(false) };
        let index = series.next_occurrence as u32;
        let repeat = &series.recurrence.0;
        let anchor = &series.anchor.0;
        let issue = if let (Some(mut current), Some(next)) = (
            repeat.occurrence(anchor, index),
            repeat.occurrence(anchor, index + 1),
        ) {
            let Json(defaults) = sqlx::query_scalar::<_, Json<CycleDefaults>>(
                "SELECT defaults FROM review_cycles WHERE company_id=$1 AND id=$2",
            )
            .bind(series.company_id)
            .bind(series.cycle_id)
            .fetch_one(&mut *tx)
            .await?;
            current.period.config.employees = defaults.employees;
            let name = current.period.name.clone();
            if insert_occurrence(
                &mut tx,
                series.company_id,
                series.cycle_id,
                series.id,
                current.period,
            )
            .await?
            .is_some()
            {
                sqlx::query("UPDATE review_period_series SET next_occurrence=next_occurrence+1,next_generation=$2 WHERE id=$1")
                    .bind(series.id).bind(next.generate_on).execute(&mut *tx).await?;
                None
            } else {
                Some(format!(
                    "A period named {name} already exists. Edit the name template and resume."
                ))
            }
        } else {
            Some("The schedule cannot produce another valid review period.".into())
        };
        if let Some(issue) = issue {
            sqlx::query("UPDATE review_period_series SET paused=true,error=$2 WHERE id=$1")
                .bind(series.id)
                .bind(issue)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(true)
    }
}

impl ReviewPeriodSeriesRepository for PostgresReviewPeriodSeries {
    async fn persist_review_period_series(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        prepared: PreparedReviewSeries,
    ) -> Result<Uuid, Error> {
        authorize(actor)?;
        let PreparedReviewSeries {
            anchor,
            repeat,
            first,
            next,
        } = prepared;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM review_cycles WHERE company_id=$1 AND id=$2 FOR SHARE",
        )
        .bind(company)
        .bind(cycle)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(Error::NotFound)?;
        validate_references(
            &mut tx,
            company,
            &anchor.config.employees,
            &anchor.config.roles,
        )
        .await?;
        validate_policy_references(&mut tx, company, &anchor.config).await?;
        let series = Uuid::new_v4();
        sqlx::query("INSERT INTO review_period_series(id,company_id,cycle_id,anchor,recurrence,next_generation) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(series).bind(company).bind(cycle).bind(Json(anchor)).bind(Json(repeat)).bind(next)
            .execute(&mut *tx).await?;
        let id = insert_occurrence(&mut tx, company, cycle, series, first)
            .await?
            .ok_or(Error::Conflict)?;
        tx.commit().await?;
        Ok(id)
    }

    async fn review_period_series(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
    ) -> Result<Vec<ReviewPeriodSeries>, Error> {
        authorize(actor)?;
        let rows=sqlx::query_as::<_,SeriesRow>("SELECT * FROM review_period_series WHERE company_id=$1 AND cycle_id=$2 ORDER BY next_generation,id")
            .bind(actor.company_id).bind(cycle).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|row| ReviewPeriodSeries {
                id: row.id,
                repeat: row.recurrence.0,
                next_generation: row.next_generation,
                paused: row.paused,
                error: row.error,
            })
            .collect())
    }

    async fn update_review_period_series(
        &self,
        actor: &CompanyContext,
        cycle: Uuid,
        series: Uuid,
        name_template: String,
        paused: bool,
    ) -> Result<(), Error> {
        authorize(actor)?;
        let mut tx = self.pool.begin().await?;
        let mut row=sqlx::query_as::<_,SeriesRow>("SELECT * FROM review_period_series WHERE company_id=$1 AND cycle_id=$2 AND id=$3 FOR UPDATE")
            .bind(actor.company_id).bind(cycle).bind(series).fetch_optional(&mut *tx).await?.ok_or(Error::NotFound)?;
        let changed = row.recurrence.0.name_template != name_template;
        row.recurrence.0.name_template = name_template;
        if (changed || !paused)
            && row
                .recurrence
                .0
                .preview(&row.anchor.0, row.next_occurrence as u32, 3)
                .is_none()
        {
            return Err(invalid_repeat());
        }
        sqlx::query("UPDATE review_period_series SET recurrence=$2,paused=$3,error=CASE WHEN $3 THEN error ELSE NULL END WHERE id=$1")
            .bind(series).bind(row.recurrence).bind(paused).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
