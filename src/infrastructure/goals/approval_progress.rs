//! Goals operations available inside an approval transaction.

use chrono::NaiveDate;
use sqlx::{Acquire, Postgres, Transaction};
use uuid::Uuid;

use crate::application::{
    access::CompanyContext,
    goals::{GoalWriteError as Error, RecordProgress},
};

use super::{goal_scope, record_measurement, refresh_ancestors};
use crate::infrastructure::access::ActorScope;

pub(in crate::infrastructure) struct PreparedProgress {
    pub goal_id: Uuid,
    pub owner: Uuid,
    pub owner_branch: Option<Uuid>,
    pub updates: Vec<RecordProgress>,
}

pub(in crate::infrastructure) async fn prepare(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    mut updates: Vec<RecordProgress>,
) -> Result<PreparedProgress, Error> {
    let company = actor.company_id;
    let goal_id = updates.first().ok_or(Error::Invalid)?.goal_id;
    let goal = goal_scope(&mut **tx, company, goal_id, scope.today).await?;
    let required = sqlx::query_scalar::<_, bool>(
        "SELECT company_requires_progress_date(c,g.goal_type) FROM goals g
         JOIN companies c ON c.id=g.company_id WHERE g.company_id=$1 AND g.id=$2",
    )
    .bind(company)
    .bind(goal_id)
    .fetch_one(&mut **tx)
    .await?;
    for update in &mut updates {
        update.effective_date = Some(if required {
            update.effective_date.ok_or(Error::EffectiveDateRequired)?
        } else {
            scope.today
        });
    }
    Ok(PreparedProgress {
        goal_id,
        owner: goal.owner_id,
        owner_branch: goal.owner_branch,
        updates,
    })
}

pub(in crate::infrastructure) async fn validate(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    updates: &[RecordProgress],
) -> Result<(), Error> {
    // Exercise the same revision, authorization and measurement checks as the final write.
    let mut savepoint = tx.begin().await?;
    apply(&mut savepoint, actor, scope, scope.today, updates.to_vec()).await?;
    savepoint.rollback().await?;
    Ok(())
}

pub(in crate::infrastructure) async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    submitted_on: NaiveDate,
    updates: Vec<RecordProgress>,
) -> Result<Vec<i64>, Error> {
    // The application use case limits a batch to one goal, whose ancestors need one refresh.
    let goal = updates.first().ok_or(Error::Invalid)?.goal_id;
    let mut revisions = Vec::with_capacity(updates.len());
    for update in updates {
        revisions.push(record_measurement(tx, actor, scope, submitted_on, update).await?);
    }
    refresh_ancestors(tx, actor.company_id, goal, scope.today).await?;
    Ok(revisions)
}
