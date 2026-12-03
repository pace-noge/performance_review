//! Goal projections used for review previews and launch snapshots.

use sqlx::PgExecutor;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(in crate::infrastructure) struct GoalEligibility {
    pub owner_id: Uuid,
    pub cycle_id: Uuid,
    pub eligible: i64,
    pub open: i64,
    pub excluded: i64,
}

pub(in crate::infrastructure) async fn eligibility<'e>(
    executor: impl PgExecutor<'e>,
    company: Uuid,
    employees: &[Uuid],
    cycles: &[Uuid],
) -> Result<Vec<GoalEligibility>, sqlx::Error> {
    sqlx::query_as(
        "SELECT g.owner_id,g.cycle_id,
            count(*) FILTER (WHERE f.outcome<>'dropped' AND f.snapshot->>'progress' IS NOT NULL) AS eligible,
            count(*) FILTER (WHERE f.goal_id IS NULL) AS open,
            count(*) FILTER (WHERE f.goal_id IS NOT NULL AND (f.outcome='dropped' OR f.snapshot->>'progress' IS NULL)) AS excluded
         FROM goals g LEFT JOIN goal_closeouts f ON f.company_id=g.company_id AND f.goal_id=g.id
         WHERE g.company_id=$1 AND g.owner_id=ANY($2) AND g.cycle_id=ANY($3) AND g.goal_type='individual' AND g.approved_version IS NOT NULL
         GROUP BY g.owner_id,g.cycle_id",
    )
    .bind(company)
    .bind(employees)
    .bind(cycles)
    .fetch_all(executor)
    .await
}

#[derive(sqlx::FromRow)]
pub(in crate::infrastructure) struct ReviewGoal {
    pub id: Uuid,
    pub title: String,
    pub outcome: Option<String>,
    pub progress: Option<String>,
}

pub(in crate::infrastructure) async fn snapshot_source<'e>(
    executor: impl PgExecutor<'e>,
    company: Uuid,
    employee: Uuid,
    cycle: Uuid,
) -> Result<Vec<ReviewGoal>, sqlx::Error> {
    sqlx::query_as(
        "SELECT g.id,g.title,f.outcome,f.snapshot->>'progress' AS progress
         FROM goals g LEFT JOIN goal_closeouts f ON f.company_id=g.company_id AND f.goal_id=g.id
         WHERE g.company_id=$1 AND g.owner_id=$2 AND g.cycle_id=$3 AND g.goal_type='individual' AND g.approved_version IS NOT NULL",
    )
    .bind(company)
    .bind(employee)
    .bind(cycle)
    .fetch_all(executor)
    .await
}
