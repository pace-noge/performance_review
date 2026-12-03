use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        goal_reports::{
            GoalReport, GoalReportFilter, GoalReportOutput, GoalReportReader, GoalReportResult,
            GoalReportRow,
        },
        goals::GoalWriteError as Error,
    },
    domain::goals::{MeasureValue, Measurement},
};

use super::access::actor_scope;

#[derive(sqlx::FromRow)]
struct ReportRow {
    id: Uuid,
    title: String,
    goal_type: String,
    owner: String,
    branch: Option<String>,
    cycle: Option<String>,
    category: Option<String>,
    subcategory: Option<String>,
    parent: Option<String>,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    progress: Option<Decimal>,
    expected: Option<Decimal>,
    lifecycle: String,
    health: Option<String>,
    health_source: Option<String>,
    check_in_at: Option<DateTime<Utc>>,
    outcome: Option<String>,
    check_in_note: Option<String>,
    closeout_note: Option<String>,
}

pub const PAGE_SIZE: i64 = 50;

macro_rules! report_query {
    ($kind:ty, $sql:expr, $actor:expr, $scope:expr, $filter:expr, $notes:expr) => {
        sqlx::query_as::<Postgres, $kind>($sql)
            .bind($actor.company_id)
            .bind($scope.employee_id)
            .bind($actor.policy.can_manage_company())
            .bind($scope.today)
            .bind($actor.membership_id)
            .bind($filter.cycle)
            .bind($filter.no_cycle)
            .bind($filter.goal_type.as_deref())
            .bind($filter.owner.as_deref())
            .bind($filter.category.as_deref())
            .bind($filter.branch.as_deref())
            .bind($filter.status.as_deref())
            .bind($notes)
            .bind($filter.starts_from)
            .bind($filter.ends_through)
    };
}

pub struct PostgresGoalReports {
    pool: PgPool,
}

impl PostgresGoalReports {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl GoalReportReader for PostgresGoalReports {
    async fn goal_report(
        &self,
        actor: &CompanyContext,
        filter: &GoalReportFilter,
        output: GoalReportOutput,
    ) -> Result<GoalReport, Error> {
        if !actor.policy.has_employee_access() && !actor.policy.can_manage_any_branch() {
            return Err(Error::Forbidden);
        }
        let (export, include_results, include_notes) = match output {
            GoalReportOutput::Page => (false, false, false),
            GoalReportOutput::Export {
                include_results,
                include_notes,
            } => (true, include_results, include_notes),
        };
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let scope = actor_scope(&mut *tx, actor).await?;
        let (company, generated_at): (String, DateTime<Utc>) =
            sqlx::query_as("SELECT display_name,now() FROM companies WHERE id=$1")
                .bind(actor.company_id)
                .fetch_one(&mut *tx)
                .await?;
        let count_query = concat!(include_str!("goal_report.sql"), "
            SELECT k,count(*) FROM report CROSS JOIN LATERAL (VALUES
                ('total'),(lifecycle),(health),(outcome),
                (CASE WHEN lifecycle='active' AND progress IS NULL THEN 'no_progress' END),
                (CASE WHEN lifecycle='active' AND expected IS NULL AND health IS NULL THEN 'no_check_in' END)
            ) labels(k) WHERE k IS NOT NULL GROUP BY k ORDER BY k");
        let mut counts = report_query!((String, i64), count_query, actor, scope, filter, false)
            .fetch_all(&mut *tx)
            .await?;
        let total = counts
            .iter()
            .find(|(key, _)| key == "total")
            .map_or(0, |(_, count)| *count);
        counts.retain(|(key, _)| key != "total");
        // Export uses the same snapshot and filters. Limit is Excel's row capacity minus the header.
        if export && total > 1_048_575 {
            return Err(Error::Invalid);
        }
        let row_query = concat!(
            include_str!("goal_report.sql"),
            "
            SELECT * FROM report ORDER BY ends_on DESC,id LIMIT $16 OFFSET $17"
        );
        let rows = report_query!(
            ReportRow,
            row_query,
            actor,
            scope,
            filter,
            export && include_notes
        )
        .bind(if export { total } else { PAGE_SIZE })
        .bind(if export { 0 } else { i64::from(filter.offset) })
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .map(|row| GoalReportRow {
            id: row.id,
            title: row.title,
            goal_type: row.goal_type,
            owner: row.owner,
            branch: row.branch,
            cycle: row.cycle,
            category: row.category,
            subcategory: row.subcategory,
            parent: row.parent,
            starts_on: row.starts_on,
            ends_on: row.ends_on,
            progress: row.progress,
            expected: row.expected,
            lifecycle: row.lifecycle,
            health: row.health,
            health_source: row.health_source,
            check_in_at: row.check_in_at,
            outcome: row.outcome,
            check_in_note: row.check_in_note,
            closeout_note: row.closeout_note,
        })
        .collect::<Vec<_>>();
        let results = if export && include_results {
            key_results(&mut tx, actor.company_id, &rows).await?
        } else {
            vec![]
        };
        tx.commit().await?;
        Ok(GoalReport {
            company,
            as_of: scope.today,
            generated_at,
            counts,
            total,
            rows,
            results,
        })
    }
}

type ResultRow = (
    Uuid,
    String,
    Option<Json<Measurement>>,
    Option<Json<MeasureValue>>,
    Option<Decimal>,
);

async fn key_results(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    rows: &[GoalReportRow],
) -> Result<Vec<GoalReportResult>, Error> {
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let rows = sqlx::query_as::<_,ResultRow>(
        "SELECT r.goal_id,r.title,r.measurement,r.actual,r.progress FROM (
            SELECT k.goal_id,CASE WHEN k.is_goal_measurement THEN g.title ELSE k.title END AS title,
                   k.measurement,CASE WHEN k.contributor_count=0 THEN k.current_value END AS actual,k.progress,k.id
            FROM goal_key_results k JOIN goals g ON g.company_id=k.company_id AND g.id=k.goal_id
            WHERE k.company_id=$1 AND k.goal_id=ANY($2)
              AND NOT EXISTS (SELECT 1 FROM goal_closeouts f WHERE f.company_id=k.company_id AND f.goal_id=k.goal_id)
            UNION ALL
            SELECT f.goal_id,r.title,r.measurement,CASE WHEN NOT r.from_children THEN r.current_value END,r.progress,r.id
            FROM goal_closeouts f CROSS JOIN LATERAL jsonb_to_recordset(f.snapshot->'results')
              AS r(id uuid,title text,measurement jsonb,current_value jsonb,progress numeric,from_children bool)
            WHERE f.company_id=$1 AND f.goal_id=ANY($2)
        ) r ORDER BY r.goal_id,r.id LIMIT 1048576",
    ).bind(company).bind(ids).fetch_all(&mut **tx).await?;
    if rows.len() > 1_048_575 {
        return Err(Error::Invalid);
    }
    Ok(rows
        .into_iter()
        .map(
            |(goal_id, title, measurement, actual, progress)| GoalReportResult {
                goal_id,
                title,
                measurement: measurement.map(|value| value.0),
                actual: actual.map(|value| value.0),
                progress,
            },
        )
        .collect())
}
