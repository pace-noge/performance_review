pub(super) mod approval_progress;
pub(super) mod imported_progress;
pub(super) mod review_read;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        goals::{
            EditableMeasurement, GoalClassification, GoalCloseout, GoalCreationOptions, GoalCycle,
            GoalDefinition, GoalDetail, GoalDetailResult, GoalEdit, GoalEmployeeChoice,
            GoalHistoryItem, GoalList, GoalListFilter, GoalListItem, GoalOutcome, GoalParentChoice,
            GoalReadRepository, GoalResultEdit, GoalSummary, GoalWriteError as Error,
            GoalWriteRepository, HealthCheckIn, KeyResultDefinition, RecordProgress,
        },
    },
    domain::goals::{
        GoalPeriod, GoalType, MeasureValue, Measurement, ProgressUpdateMethod, measure_progress,
    },
};

use crate::domain::goal_health::{HealthStatus, HealthThresholds, active_health};

use super::{
    access::{ActorScope, ActorScopeError, actor_scope},
    postgres_transactions::lock_company,
};

pub struct PostgresGoals {
    pool: PgPool,
}

impl PostgresGoals {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl From<ActorScopeError> for Error {
    fn from(error: ActorScopeError) -> Self {
        match error {
            ActorScopeError::Inactive => Self::Forbidden,
            ActorScopeError::Storage(error) => Self::from(error),
        }
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        if error
            .as_database_error()
            .is_some_and(|error| error.is_foreign_key_violation() || error.is_check_violation())
        {
            return Self::Invalid;
        }
        Self::Storage(error.into())
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct GoalScope {
    pub(super) owner_id: Uuid,
    goal_type: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    pub(super) owner_branch: Option<Uuid>,
}

impl GoalScope {
    fn period(&self) -> GoalPeriod {
        GoalPeriod {
            start: self.starts_on,
            end: self.ends_on,
        }
    }

    fn kind(&self) -> Result<GoalType, Error> {
        parse_kind(&self.goal_type)
    }
}

fn parse_kind(kind: &str) -> Result<GoalType, Error> {
    match kind {
        "individual" => Ok(GoalType::Individual),
        "team" => Ok(GoalType::Team),
        "organization" => Ok(GoalType::Organization),
        "company" => Ok(GoalType::Company),
        _ => Err(Error::Storage("unknown stored goal type".into())),
    }
}

fn kind_name(kind: GoalType) -> &'static str {
    match kind {
        GoalType::Individual => "individual",
        GoalType::Team => "team",
        GoalType::Organization => "organization",
        GoalType::Company => "company",
    }
}

pub(super) async fn goal_scope<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    company: Uuid,
    id: Uuid,
    today: NaiveDate,
) -> Result<GoalScope, Error> {
    sqlx::query_as(
        "SELECT g.owner_id,g.goal_type,g.starts_on,g.ends_on,w.branch_id AS owner_branch
         FROM goals g LEFT JOIN work_assignments w ON w.company_id=g.company_id AND w.employee_id=g.owner_id
            AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
         WHERE g.company_id=$1 AND g.id=$2",
    )
    .bind(company).bind(id).bind(today).fetch_optional(executor).await?.ok_or(Error::NotFound)
}

fn admin_for(actor: &CompanyContext, branch: Option<Uuid>) -> bool {
    actor.policy.can_manage_company() || branch.is_some_and(|id| actor.policy.can_manage_branch(id))
}

async fn ensure_open(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
) -> Result<(), Error> {
    let closed = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM goal_closeouts WHERE company_id=$1 AND goal_id=$2)",
    )
    .bind(company)
    .bind(goal)
    .fetch_one(&mut **tx)
    .await?;
    if closed {
        return Err(Error::CloseoutConflict);
    }
    Ok(())
}

pub(super) async fn refresh_ancestors(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal_id: Uuid,
    today: NaiveDate,
) -> Result<(), Error> {
    // Refresh bottom-up so each parent reads the child summary written in this transaction.
    let mut next = Some(goal_id);
    while let Some(goal) = next {
        // SQL keeps the manual contribution available when the last aligned child moves away.
        sqlx::query("SELECT refresh_goal_progress_node($1,$2,$3)")
            .bind(company)
            .bind(goal)
            .bind(today)
            .execute(&mut **tx)
            .await?;

        next = sqlx::query_scalar("SELECT parent_goal_id FROM goals WHERE company_id=$1 AND id=$2")
            .bind(company)
            .bind(goal)
            .fetch_one(&mut **tx)
            .await?;
    }
    Ok(())
}

pub(super) async fn owner_branch(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    owner: Uuid,
    today: NaiveDate,
) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT w.branch_id FROM employees e LEFT JOIN work_assignments w ON w.company_id=e.company_id
                 AND w.employee_id=e.id AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
             WHERE e.company_id=$1 AND e.id=$2 AND e.active",
        ).bind(company).bind(owner).bind(today)
            .fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)
}

pub(super) async fn validate_alignment(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    kind: GoalType,
    period: GoalPeriod,
    alignment: Option<&crate::application::goals::Alignment>,
) -> Result<(), Error> {
    if let Some(link) = alignment {
        let parent = sqlx::query_as::<_, GoalScope>(
            "SELECT owner_id,goal_type,starts_on,ends_on,NULL::uuid AS owner_branch
                 FROM goals WHERE company_id=$1 AND id=$2",
        )
        .bind(company)
        .bind(link.parent_goal_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(Error::InvalidAlignment)?;
        if !kind.can_align_to(parent.kind()?) || !parent.period().contains(period) {
            return Err(Error::InvalidAlignment);
        }
        if let Some(result) = link.parent_result_id {
            let valid = sqlx::query_scalar::<_,bool>(
                    "SELECT EXISTS(SELECT 1 FROM goal_key_results WHERE company_id=$1 AND goal_id=$2 AND id=$3 AND NOT is_goal_measurement)",
                ).bind(company).bind(link.parent_goal_id).bind(result).fetch_one(&mut **tx).await?;
            if !valid {
                return Err(Error::InvalidAlignment);
            }
        }
    }

    Ok(())
}

#[derive(sqlx::FromRow)]
struct StoredResult {
    id: Uuid,
    title: String,
    standalone: bool,
    measurement: Option<Json<Measurement>>,
    progress: Option<Decimal>,
    manual_progress: Option<Decimal>,
    from_children: bool,
    actual: Option<Json<crate::domain::goals::MeasureValue>>,
    has_children: bool,
    updaters: Vec<Uuid>,
}

async fn goal_results(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
) -> Result<Vec<StoredResult>, Error> {
    Ok(sqlx::query_as(
        "SELECT r.id,r.title,r.is_goal_measurement AS standalone,r.measurement,r.progress,r.manual_progress,r.contributor_count>0 AS from_children,r.current_value AS actual,
                EXISTS(SELECT 1 FROM goals c WHERE c.company_id=r.company_id AND c.parent_goal_id=r.goal_id
                         AND (c.parent_result_id=r.id OR (r.is_goal_measurement AND c.parent_result_id IS NULL))) OR EXISTS(
                    SELECT 1 FROM goal_assignment_batches b
                    JOIN goal_assignment_branches a ON (a.company_id,a.batch_id)=(b.company_id,b.id)
                    WHERE b.company_id=r.company_id AND b.parent_goal_id=r.goal_id
                      AND b.parent_result_id=r.id AND a.status='pending'
                ) AS has_children,
                ARRAY(SELECT d.employee_id FROM goal_progress_updaters d WHERE d.company_id=r.company_id
                         AND d.goal_id=r.goal_id AND d.key_result_id=r.id ORDER BY d.employee_id) AS updaters
         FROM goal_key_results r WHERE r.company_id=$1 AND r.goal_id=$2 ORDER BY r.is_goal_measurement DESC,lower(r.title),r.id",
    ).bind(company).bind(goal).fetch_all(&mut **tx).await?)
}

async fn edit_goal_results(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
    definition: &mut GoalDefinition,
    results: Vec<GoalResultEdit>,
) -> Result<(), Error> {
    let current = goal_results(tx, company, goal).await?;
    let mut existing = current
        .into_iter()
        .map(|row| (row.id, row))
        .collect::<std::collections::HashMap<_, _>>();
    let mut changes = Vec::with_capacity(results.len());
    for result in results {
        let before = result
            .id
            .map(|id| existing.remove(&id).ok_or(Error::NotFound))
            .transpose()?;
        changes.push((before, result));
    }
    if existing
        .values()
        .any(|r| r.has_children || r.actual.is_some())
    {
        return Err(Error::ResultInUse);
    }
    for id in existing.keys() {
        sqlx::query("DELETE FROM goal_key_results WHERE company_id=$1 AND goal_id=$2 AND id=$3")
            .bind(company)
            .bind(goal)
            .bind(id)
            .execute(&mut **tx)
            .await?;
    }
    definition.measurement = None;
    definition.updater_employee_ids.clear();
    definition.results.clear();
    for (before, mut result) in changes {
        let title = if result.standalone {
            &definition.title
        } else {
            &result.title
        };
        result.updater_employee_ids.sort_unstable();
        result.updater_employee_ids.dedup();
        if let Some(before) = before {
            let changed = before.measurement.as_ref().map(|m| &m.0) != result.measurement.as_ref();
            if before.has_children && before.standalone != result.standalone {
                return Err(Error::ResultInUse);
            }
            let progress = if !changed {
                before.manual_progress
            } else if let Some(actual) = before.actual {
                let measurement = result.measurement.as_ref().ok_or(Error::ResultInUse)?;
                if let (
                    Some(Json(Measurement::Numeric { kind: old, .. })),
                    Measurement::Numeric { kind: new, .. },
                ) = (&before.measurement, measurement)
                    && std::mem::discriminant(old) != std::mem::discriminant(new)
                {
                    return Err(Error::ResultInUse);
                }
                Some(
                    measure_progress(measurement, &actual.0)
                        .map_err(|_| Error::ResultInUse)?
                        .percent(),
                )
            } else {
                result.measurement.as_ref().map(|_| Decimal::ZERO)
            };
            // Bump the revision when the definition changes so open progress drafts become stale.
            let updater_changed = before.updaters != result.updater_employee_ids;
            sqlx::query("UPDATE goal_key_results SET title=$4,measurement=$5,manual_progress=$6,is_goal_measurement=$7,
                         revision=revision + CASE WHEN $8 THEN 1 ELSE 0 END
                         WHERE company_id=$1 AND goal_id=$2 AND id=$3")
                .bind(company).bind(goal).bind(before.id).bind(title).bind(result.measurement.as_ref().map(Json))
                .bind(progress).bind(result.standalone).bind(changed)
                .execute(&mut **tx).await?;
            if updater_changed {
                sqlx::query("DELETE FROM goal_progress_updaters WHERE company_id=$1 AND goal_id=$2 AND key_result_id=$3")
                    .bind(company).bind(goal).bind(before.id).execute(&mut **tx).await?;
                insert_updaters(
                    tx,
                    company,
                    goal,
                    before.id,
                    result.updater_employee_ids.clone(),
                )
                .await?;
            }
        } else {
            let id = Uuid::new_v4();
            sqlx::query("INSERT INTO goal_key_results(id,company_id,goal_id,title,measurement,manual_progress,is_goal_measurement)
                         VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(id).bind(company).bind(goal).bind(title).bind(result.measurement.as_ref().map(Json))
                .bind(result.measurement.as_ref().map(|_| Decimal::ZERO)).bind(result.standalone)
                .execute(&mut **tx).await?;
            insert_updaters(tx, company, goal, id, result.updater_employee_ids.clone()).await?;
        }
        if result.standalone {
            definition.measurement = result.measurement;
            definition.updater_employee_ids = result.updater_employee_ids;
        } else {
            definition.results.push(KeyResultDefinition {
                title: result.title,
                measurement: result.measurement,
                updater_employee_id: None,
                updater_employee_ids: result.updater_employee_ids,
            });
        }
    }
    Ok(())
}

async fn category_ids(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    selection: Option<&GoalClassification>,
) -> Result<(Option<Uuid>, Option<Uuid>), Error> {
    let Some(selection) = selection else {
        return Ok((None, None));
    };
    let valid = sqlx::query_scalar::<_,bool>(
        "SELECT EXISTS(SELECT 1 FROM goal_categories WHERE company_id=$1 AND id=$2 AND parent_id IS NULL)
           AND ($3::uuid IS NULL OR EXISTS(SELECT 1 FROM goal_categories
                  WHERE company_id=$1 AND id=$3 AND parent_id=$2))",
    ).bind(company).bind(selection.category_id).bind(selection.subcategory_id).fetch_one(&mut **tx).await?;
    if !valid {
        return Err(Error::InvalidCategory);
    }
    Ok((Some(selection.category_id), selection.subcategory_id))
}

pub(super) async fn validate_cycle(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    cycle: Option<Uuid>,
    period: GoalPeriod,
    allow_archived: bool,
) -> Result<(), Error> {
    let Some(cycle) = cycle else { return Ok(()) };
    let valid = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM goal_cycles WHERE company_id=$1 AND id=$2
          AND starts_on <= $3 AND ends_on >= $4 AND ($5 OR NOT archived))",
    )
    .bind(company)
    .bind(cycle)
    .bind(period.start)
    .bind(period.end)
    .bind(allow_archived)
    .fetch_one(&mut **tx)
    .await?;
    if !valid {
        return Err(Error::Invalid);
    }
    Ok(())
}

async fn bulk_goal_access(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
    employee: Option<Uuid>,
) -> Result<Option<bool>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(coalesce(r.reviewer_override_id,b.reviewer_id)=$3,false)
             OR EXISTS(SELECT 1 FROM goal_progress_updaters u
                      WHERE (u.company_id,u.goal_id)=(r.company_id,r.goal_id) AND u.employee_id=$3)
         FROM goal_assignment_recipients r
         JOIN goal_assignment_batches b ON (b.company_id,b.id)=(r.company_id,r.batch_id)
         WHERE r.company_id=$1 AND r.goal_id=$2
         UNION ALL
         SELECT coalesce(l.reviewer_id=$3,false)
             OR EXISTS(SELECT 1 FROM goal_progress_updaters u
                       WHERE (u.company_id,u.goal_id)=(l.company_id,l.goal_id) AND u.employee_id=$3)
         FROM legacy_kpi_goal_links l WHERE l.company_id=$1 AND l.goal_id=$2",
    )
    .bind(company)
    .bind(goal)
    .bind(employee)
    .fetch_optional(&mut **tx)
    .await?)
}

pub(super) async fn apply_goal_edit(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    edit: GoalEdit,
) -> Result<(), Error> {
    let company = actor.company_id;
    let id = edit.goal_id;
    let goal = goal_scope(&mut **tx, company, id, scope.today).await?;
    if !admin_for(actor, goal.owner_branch) && scope.employee_id != Some(goal.owner_id) {
        return Err(Error::Forbidden);
    }
    if bulk_goal_access(tx, company, id, None).await?.is_some() {
        return Err(Error::Forbidden);
    }
    ensure_open(tx, company, id).await?;
    let (version, Json(mut definition)) = sqlx::query_as::<_, (i64, Json<GoalDefinition>)>(
        "SELECT g.approved_version,v.definition FROM goals g JOIN goal_versions v
         ON v.company_id=g.company_id AND v.goal_id=g.id AND v.version=g.approved_version
         WHERE g.company_id=$1 AND g.id=$2",
    )
    .bind(company)
    .bind(id)
    .fetch_one(&mut **tx)
    .await?;
    if version != edit.expected_version {
        return Err(Error::VersionConflict);
    }
    if edit.owner_id != goal.owner_id {
        let branch = owner_branch(tx, company, edit.owner_id, scope.today).await?;
        if !admin_for(actor, branch) {
            return Err(Error::Forbidden);
        }
    }
    let old_parent = definition.alignment.as_ref().map(|a| a.parent_goal_id);
    let new_parent = edit.alignment.as_ref().map(|a| a.parent_goal_id);
    let old_result = definition
        .alignment
        .as_ref()
        .and_then(|a| a.parent_result_id);
    let new_result = edit.alignment.as_ref().and_then(|a| a.parent_result_id);
    let schedule_changed =
        definition.period != edit.period || (old_parent, old_result) != (new_parent, new_result);
    if schedule_changed {
        if scope.today > goal.ends_on || scope.today > edit.period.end {
            return Err(Error::OutsidePeriod);
        }
        if definition.repeat.is_some() && definition.period != edit.period {
            return Err(Error::Invalid);
        }
        let outside = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM goals WHERE company_id=$1 AND parent_goal_id=$2
                        AND (starts_on<$3 OR ends_on>$4))
                 OR EXISTS(SELECT 1 FROM goal_assignment_batches b
                       JOIN goal_assignment_branches a ON (a.company_id,a.batch_id)=(b.company_id,b.id)
                       WHERE b.company_id=$1 AND b.parent_goal_id=$2 AND a.status='pending'
                         AND (b.starts_on<$3 OR b.ends_on>$4))
                 OR EXISTS(SELECT 1 FROM goal_progress_updates WHERE company_id=$1 AND goal_id=$2
                        AND effective_date NOT BETWEEN $3 AND $4)",
        )
        .bind(company)
        .bind(id)
        .bind(edit.period.start)
        .bind(edit.period.end)
        .fetch_one(&mut **tx)
        .await?;
        if outside {
            return Err(Error::InvalidAlignment);
        }
        validate_alignment(
            tx,
            company,
            definition.goal_type,
            edit.period,
            edit.alignment.as_ref(),
        )
        .await?;
    }
    let (category, subcategory) = category_ids(tx, company, edit.classification.as_ref()).await?;
    validate_cycle(
        tx,
        company,
        edit.cycle_id,
        edit.period,
        definition.cycle_id == edit.cycle_id,
    )
    .await?;
    definition.cycle_id = edit.cycle_id;
    definition.classification = edit.classification;
    definition.title = edit.title;
    definition.description = edit.description;
    definition.owner_id = edit.owner_id;
    definition.period = edit.period;
    definition.alignment = edit.alignment;
    let measurements_changed = edit.results.is_some();
    if let Some(results) = edit.results {
        if scope.today > goal.ends_on || scope.today > edit.period.end {
            return Err(Error::OutsidePeriod);
        }
        edit_goal_results(tx, company, id, &mut definition, results).await?;
    }
    let next = version + 1;
    sqlx::query("UPDATE goals SET title=$3,description=$4,owner_id=$5,starts_on=$6,ends_on=$7,
                       parent_goal_id=$8,parent_result_id=$9,approved_version=$10,category_id=$11,subcategory_id=$12,cycle_id=$13 WHERE company_id=$1 AND id=$2")
        .bind(company).bind(id).bind(&definition.title).bind(&definition.description).bind(definition.owner_id)
        .bind(definition.period.start).bind(definition.period.end).bind(new_parent).bind(new_result).bind(next).bind(category).bind(subcategory).bind(definition.cycle_id)
        .execute(&mut **tx).await?;
    sqlx::query(
        "INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition)
                 VALUES($1,$2,$3,$4,$5)",
    )
    .bind(company)
    .bind(id)
    .bind(next)
    .bind(actor.membership_id)
    .bind(Json(definition))
    .execute(&mut **tx)
    .await?;
    if schedule_changed || measurements_changed {
        refresh_ancestors(tx, company, id, scope.today).await?;
        if let Some(parent) = old_parent.filter(|parent| Some(*parent) != new_parent) {
            refresh_ancestors(tx, company, parent, scope.today).await?;
        }
    }
    Ok(())
}

pub(super) async fn insert_goal(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    definition: GoalDefinition,
) -> Result<Uuid, Error> {
    let company = actor.company_id;
    let owner_branch = owner_branch(tx, company, definition.owner_id, scope.today).await?;
    if !admin_for(actor, owner_branch)
        && !(actor.policy.has_employee_access() && scope.employee_id == Some(definition.owner_id))
    {
        return Err(Error::Forbidden);
    }
    if scope.today > definition.period.end {
        return Err(Error::OutsidePeriod);
    }

    insert_goal_record(
        tx,
        company,
        actor.membership_id,
        scope.today,
        definition,
        false,
    )
    .await
}

/// Persist a goal after the caller has authorized its creation workflow.
pub(super) async fn insert_goal_record(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    creator: Uuid,
    today: NaiveDate,
    definition: GoalDefinition,
    allow_archived_cycle: bool,
) -> Result<Uuid, Error> {
    validate_alignment(
        tx,
        company,
        definition.goal_type,
        definition.period,
        definition.alignment.as_ref(),
    )
    .await?;

    let (category, subcategory) =
        category_ids(tx, company, definition.classification.as_ref()).await?;
    validate_cycle(
        tx,
        company,
        definition.cycle_id,
        definition.period,
        allow_archived_cycle,
    )
    .await?;
    let id = Uuid::new_v4();
    sqlx::query(
            "INSERT INTO goals(id,company_id,owner_id,creator_membership_id,goal_type,title,description,
                 starts_on,ends_on,approved_version,parent_goal_id,parent_result_id,category_id,subcategory_id,cycle_id)
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,1,$10,$11,$12,$13,$14)",
        ).bind(id).bind(company).bind(definition.owner_id).bind(creator)
            .bind(kind_name(definition.goal_type)).bind(&definition.title).bind(&definition.description)
            .bind(definition.period.start).bind(definition.period.end)
            .bind(definition.alignment.as_ref().map(|link|link.parent_goal_id))
            .bind(definition.alignment.as_ref().and_then(|link|link.parent_result_id))
            .bind(category).bind(subcategory).bind(definition.cycle_id)
            .execute(&mut **tx).await?;
    sqlx::query(
            "INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition) VALUES($1,$2,1,$3,$4)",
        ).bind(company).bind(id).bind(creator).bind(Json(&definition))
            .execute(&mut **tx).await?;
    if let Some(repeat) = definition.repeat {
        let next = repeat
            .next_start(definition.period)
            .map_err(Error::Measurement)?;
        sqlx::query(
            "INSERT INTO goal_series(company_id,initial_goal_id,frequency,anchor_date,next_start,next_scheduled_on)
             VALUES($1,$2,$3,$4,$5,$5::date-1)",
        ).bind(company).bind(id).bind(repeat.key()).bind(definition.period.start).bind(next)
            .execute(&mut **tx).await?;
    }
    if let Some(measurement) = definition.measurement {
        let result = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO goal_key_results(id,company_id,goal_id,title,measurement,manual_progress,is_goal_measurement)
             VALUES($1,$2,$3,$4,$5,0,true)",
        ).bind(result).bind(company).bind(id).bind(&definition.title).bind(Json(measurement))
            .execute(&mut **tx).await?;
        insert_updaters(tx, company, id, result, definition.updater_employee_ids).await?;
    }
    for result in definition.results {
        let result_id = Uuid::new_v4();
        let progress = result.measurement.as_ref().map(|_| Decimal::ZERO);
        sqlx::query(
            "INSERT INTO goal_key_results(id,company_id,goal_id,title,measurement,manual_progress)
             VALUES($1,$2,$3,$4,$5,$6)",
        )
        .bind(result_id)
        .bind(company)
        .bind(id)
        .bind(result.title)
        .bind(result.measurement.map(Json))
        .bind(progress)
        .execute(&mut **tx)
        .await?;
        let mut updaters = result.updater_employee_ids;
        updaters.extend(result.updater_employee_id);
        insert_updaters(tx, company, id, result_id, updaters).await?;
    }
    refresh_ancestors(tx, company, id, today).await?;
    Ok(id)
}

async fn insert_updaters(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
    result: Uuid,
    mut updaters: Vec<Uuid>,
) -> Result<(), Error> {
    updaters.sort_unstable();
    updaters.dedup();
    if updaters.is_empty() {
        return Ok(());
    }
    let inserted = sqlx::query(
        "INSERT INTO goal_progress_updaters(company_id,goal_id,key_result_id,employee_id)
         SELECT $1,$2,$3,id FROM employees WHERE company_id=$1 AND active AND id=ANY($4)",
    )
    .bind(company)
    .bind(goal)
    .bind(result)
    .bind(&updaters)
    .execute(&mut **tx)
    .await?;
    if inserted.rows_affected() != updaters.len() as u64 {
        return Err(Error::Invalid);
    }
    Ok(())
}

pub(super) async fn apply_progress(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    submitted_on: NaiveDate,
    update: RecordProgress,
) -> Result<i64, Error> {
    let id = update.goal_id;
    let revision = record_measurement(tx, actor, scope, submitted_on, update).await?;
    refresh_ancestors(tx, actor.company_id, id, scope.today).await?;
    Ok(revision)
}

async fn record_measurement(
    tx: &mut Transaction<'_, Postgres>,
    actor: &CompanyContext,
    scope: &ActorScope,
    submitted_on: NaiveDate,
    update: RecordProgress,
) -> Result<i64, Error> {
    let company = actor.company_id;
    let goal = goal_scope(&mut **tx, company, update.goal_id, scope.today).await?;
    let (measurement, updater, revision, latest, from_children, last_effective, legacy_mode) = sqlx::query_as::<
        _,
        (
            Option<Json<Measurement>>,
            bool,
            i64,
            Option<Json<MeasureValue>>,
            bool,
            Option<NaiveDate>,
            Option<String>,
        ),
    >(
        "SELECT r.measurement, EXISTS(
                    SELECT 1 FROM goal_progress_updaters u
                    WHERE u.company_id=r.company_id AND u.goal_id=r.goal_id
                      AND u.key_result_id=r.id AND u.employee_id=$4
                 ), r.revision, r.current_value, EXISTS(
                    SELECT 1 FROM goals c WHERE c.company_id=r.company_id AND c.parent_goal_id=r.goal_id
                      AND (c.parent_result_id=r.id OR (r.is_goal_measurement AND c.parent_result_id IS NULL))
                      AND c.starts_on<=$5
                 ), r.current_effective_date, l.progress_mode FROM goal_key_results r
                 LEFT JOIN legacy_kpi_goal_links l ON (l.company_id,l.goal_id)=(r.company_id,r.goal_id)
                 WHERE r.company_id=$1 AND r.goal_id=$2 AND r.id=$3",
    )
    .bind(company)
    .bind(update.goal_id)
    .bind(update.key_result_id)
    .bind(scope.employee_id)
    .bind(scope.today)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(Error::NotFound)?;
    let managed = bulk_goal_access(tx, company, update.goal_id, None)
        .await?
        .is_some();
    if !updater
        && (managed
            || (!admin_for(actor, goal.owner_branch) && scope.employee_id != Some(goal.owner_id)))
    {
        return Err(Error::Forbidden);
    }
    ensure_open(tx, company, update.goal_id).await?;
    if from_children {
        return Err(Error::ProgressFromChildren);
    }
    if !goal.period().includes(submitted_on) {
        return Err(Error::OutsidePeriod);
    }
    if revision != update.expected_revision {
        return Err(Error::VersionConflict);
    }
    let effective = update.effective_date.unwrap_or(submitted_on);
    if effective > submitted_on || !goal.period().includes(effective) {
        return Err(Error::InvalidEffectiveDate);
    }
    let (actual, progress) = if let Some(Json(measurement)) = measurement {
        if measurement.update_method() != update.update_method {
            return Err(Error::VersionConflict);
        }
        let actual = measurement
            .resolve_update(latest.as_ref().map(|value| &value.0), &update.value)
            .map_err(Error::Measurement)?;
        let progress = measure_progress(&measurement, &actual).map_err(Error::Measurement)?;
        (actual, Some(progress.percent()))
    } else {
        use crate::domain::kpi_check_ins::ProgressMode;
        let method = match legacy_mode.as_deref().and_then(ProgressMode::from_key) {
            Some(ProgressMode::LatestValue) => ProgressUpdateMethod::SetCurrentValue,
            Some(ProgressMode::Accumulate) => ProgressUpdateMethod::AddChange,
            None => return Err(Error::Invalid),
        };
        if update.update_method != method {
            return Err(Error::VersionConflict);
        }
        let MeasureValue::Decimal(entered) = update.value else {
            return Err(Error::Measurement(
                crate::domain::goals::GoalError::InvalidValue,
            ));
        };
        let actual = if method == ProgressUpdateMethod::AddChange {
            let previous = match latest {
                Some(Json(MeasureValue::Decimal(value))) => value,
                None => Decimal::ZERO,
                _ => return Err(Error::Invalid),
            };
            previous.checked_add(entered).ok_or(Error::Measurement(
                crate::domain::goals::GoalError::InvalidValue,
            ))?
        } else {
            entered
        };
        // Tracking-only Goals record actuals without assigning a progress percentage.
        (MeasureValue::Decimal(actual), None)
    };
    let next_revision = revision + 1;
    let is_change = update.update_method == ProgressUpdateMethod::AddChange;
    let change = is_change.then_some(Json(update.value));
    sqlx::query(
        "INSERT INTO goal_progress_updates(company_id,goal_id,key_result_id,revision,actor_membership_id,
             submitted_on,value,note,change_value,effective_date)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
    ).bind(company).bind(update.goal_id).bind(update.key_result_id).bind(next_revision)
        .bind(actor.membership_id).bind(submitted_on).bind(Json(&actual)).bind(update.note).bind(change).bind(effective)
        .execute(&mut **tx).await?;
    // Backdated absolute entries belong in history. Deltas always modify the approved total.
    if is_change || last_effective.is_none_or(|date| effective >= date) {
        sqlx::query(
            "UPDATE goal_key_results SET manual_progress=$2,revision=$3,current_value=$4,
                      current_effective_date=greatest(current_effective_date,$5) WHERE id=$1",
        )
        .bind(update.key_result_id)
        .bind(progress)
        .bind(next_revision)
        .bind(Json(actual))
        .bind(effective)
        .execute(&mut **tx)
        .await?;
    } else {
        sqlx::query("UPDATE goal_key_results SET revision=$2 WHERE id=$1")
            .bind(update.key_result_id)
            .bind(next_revision)
            .execute(&mut **tx)
            .await?;
    }
    Ok(next_revision)
}

#[derive(sqlx::FromRow)]
struct EditableRow {
    legacy_mode: Option<String>,
    legacy_unit: Option<String>,
    legacy_target: Option<Decimal>,
    requires_effective_date: bool,
    starts_on: NaiveDate,
    goal_id: Uuid,
    result_id: Uuid,
    goal_title: String,
    result_title: Option<String>,
    measurement: Option<Json<Measurement>>,
    current: Option<Json<crate::domain::goals::MeasureValue>>,
    progress: Option<Decimal>,
    revision: i64,
}

async fn health_thresholds<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    company: Uuid,
) -> Result<HealthThresholds, Error> {
    let (on_track_gap, at_risk_gap) = sqlx::query_as(
        "SELECT goal_health_on_track_gap,goal_health_at_risk_gap FROM companies WHERE id=$1",
    )
    .bind(company)
    .fetch_one(executor)
    .await?;
    Ok(HealthThresholds {
        on_track_gap,
        at_risk_gap,
    })
}

impl GoalReadRepository for PostgresGoals {
    async fn health_settings(&self, actor: &CompanyContext) -> Result<HealthThresholds, Error> {
        if !actor.policy.can_manage_company() {
            return Err(Error::Forbidden);
        }
        actor_scope(&self.pool, actor).await?;
        health_thresholds(&self.pool, actor.company_id).await
    }

    async fn cycles(&self, actor: &CompanyContext) -> Result<Vec<GoalCycle>, Error> {
        actor_scope(&self.pool, actor).await?;
        if !actor.policy.has_employee_access() && !actor.policy.can_manage_any_branch() {
            return Err(Error::Forbidden);
        }
        let rows = sqlx::query_as::<_, (Uuid, String, NaiveDate, NaiveDate, bool)>(
            "SELECT id,name,starts_on,ends_on,archived FROM goal_cycles WHERE company_id=$1 ORDER BY starts_on DESC,id",
        ).bind(actor.company_id).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, starts_on, ends_on, archived)| GoalCycle {
                id,
                name,
                starts_on,
                ends_on,
                archived,
            })
            .collect())
    }

    async fn detail(&self, actor: &CompanyContext, id: Uuid) -> Result<GoalDetail, Error> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        let scope = actor_scope(&mut *tx, actor).await?;
        let company = actor.company_id;
        let goal = goal_scope(&mut *tx, company, id, scope.today).await?;
        let bulk_access = bulk_goal_access(&mut tx, company, id, scope.employee_id).await?;
        if !actor.policy.can_manage_any_branch()
            && !actor.policy.has_employee_access()
            && bulk_access != Some(true)
        {
            return Err(Error::Forbidden);
        }
        let owner_or_admin =
            admin_for(actor, goal.owner_branch) || scope.employee_id == Some(goal.owner_id);
        if goal.kind()? == GoalType::Individual && !owner_or_admin && bulk_access != Some(true) {
            let delegated = bulk_access.is_none()
                && sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM goal_progress_updaters
                 WHERE company_id=$1 AND goal_id=$2 AND employee_id=$3)",
                )
                .bind(company)
                .bind(id)
                .bind(scope.employee_id)
                .fetch_one(&mut *tx)
                .await?;
            if !delegated {
                return Err(Error::NotFound);
            }
        }
        let can_edit = owner_or_admin && bulk_access.is_none();
        let (version, Json(definition), owner_name, parent_title, parent_result_title, progress, category_name, subcategory_name, reported) =
            sqlx::query_as::<_, (i64, Json<GoalDefinition>, String, Option<String>, Option<String>, Option<Decimal>, Option<String>, Option<String>, bool)>(
                "SELECT g.approved_version,v.definition,e.name,p.title,r.title,s.progress,k.name,sub.name,s.has_reported_progress
                 FROM goals g JOIN goal_versions v ON v.company_id=g.company_id AND v.goal_id=g.id AND v.version=g.approved_version
                 JOIN employees e ON e.company_id=g.company_id AND e.id=g.owner_id
                 JOIN goal_progress_summaries s ON s.company_id=g.company_id AND s.goal_id=g.id
                 LEFT JOIN goals p ON p.company_id=g.company_id AND p.id=g.parent_goal_id
                 LEFT JOIN goal_key_results r ON r.company_id=p.company_id AND r.goal_id=p.id AND r.id=g.parent_result_id
                 LEFT JOIN goal_categories k ON k.company_id=g.company_id AND k.id=g.category_id
                 LEFT JOIN goal_categories sub ON sub.company_id=g.company_id AND sub.id=g.subcategory_id
                 WHERE g.company_id=$1 AND g.id=$2",
            ).bind(company).bind(id).fetch_one(&mut *tx).await?;
        let closeout = sqlx::query_as::<_, (String, String, chrono::DateTime<chrono::Utc>)>(
            "SELECT outcome,note,closed_at FROM goal_closeouts WHERE company_id=$1 AND goal_id=$2",
        )
        .bind(company)
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?
        .map(|(outcome, note, closed_at)| GoalCloseout {
            outcome,
            note,
            closed_at,
        });
        let results: Vec<GoalDetailResult> = goal_results(&mut tx, company, id)
            .await?
            .into_iter()
            .map(|row| GoalDetailResult {
                id: row.id,
                title: row.title,
                standalone: row.standalone,
                measurement: row.measurement.map(|m| m.0),
                progress: row.progress,
                in_use: row.has_children || row.actual.is_some(),
                from_children: row.from_children,
                updater_employee_ids: row.updaters,
            })
            .collect();
        let can_edit = can_edit && closeout.is_none();
        let history = sqlx::query_as::<_, (String, NaiveDate, Json<MeasureValue>, String, Option<Json<MeasureValue>>, NaiveDate)>(
            "SELECT CASE WHEN r.is_goal_measurement THEN g.title ELSE r.title END,u.submitted_on,u.value,u.note,u.change_value,u.effective_date
             FROM goal_progress_updates u JOIN goal_key_results r
                ON r.company_id=u.company_id AND r.goal_id=u.goal_id AND r.id=u.key_result_id
             JOIN goals g ON g.company_id=u.company_id AND g.id=u.goal_id
             WHERE u.company_id=$1 AND u.goal_id=$2
             ORDER BY u.effective_date DESC,u.recorded_at DESC,u.key_result_id,u.revision DESC LIMIT 20",
        ).bind(company).bind(id).fetch_all(&mut *tx).await?.into_iter().map(|(title,submitted_on,Json(value),note,change,effective_date)|
            GoalHistoryItem {title,submitted_on,effective_date,value,note,change:change.map(|value|value.0)}).collect();
        let health_history = sqlx::query_as::<_, (Option<String>, String, chrono::DateTime<chrono::Utc>)>(
            "SELECT status,note,recorded_at FROM goal_health_check_ins WHERE company_id=$1 AND goal_id=$2 ORDER BY id DESC LIMIT 20",
        ).bind(company).bind(id).fetch_all(&mut *tx).await?.into_iter().map(|(status,note,recorded_at)| HealthCheckIn {
            status: status.as_deref().and_then(HealthStatus::from_key), note, recorded_at,
        }).collect::<Vec<_>>();
        let manual_only = results.iter().any(|row| {
            row.standalone
                && !row.from_children
                && matches!(
                    row.measurement,
                    Some(Measurement::Boolean { .. } | Measurement::Date { .. })
                )
        });
        let health = active_health(
            goal.period(),
            scope.today,
            closeout.is_some(),
            progress.filter(|_| reported),
            manual_only,
            health_history.first().and_then(|row| row.status),
            health_thresholds(&mut *tx, company).await?,
        );
        let can_check_in = health.is_some()
            && (admin_for(actor, goal.owner_branch)
                || (actor.policy.has_employee_access()
                    && scope.employee_id == Some(goal.owner_id)));
        let legacy_measurement = sqlx::query_as::<_, (String, Decimal, Option<Decimal>, String)>(
            "SELECT l.unit,l.target,coalesce((r.current_value->>'data')::numeric,l.actual),l.progress_mode
             FROM legacy_kpi_goal_links l
             LEFT JOIN goal_key_results r ON (r.company_id,r.goal_id)=(l.company_id,l.goal_id)
             WHERE l.company_id=$1 AND l.goal_id=$2",
        ).bind(company).bind(id).fetch_optional(&mut *tx).await?
            .map(|(unit,target,actual,mode)| {
                let mode=crate::domain::kpi_check_ins::ProgressMode::from_key(&mode)
                    .ok_or_else(|| Error::Storage("invalid legacy KPI progress mode".into()))?;
                Ok::<_,Error>(crate::application::goals::LegacyGoalMeasurement {unit,target,actual,mode})
            }).transpose()?;
        tx.commit().await?;
        Ok(GoalDetail {
            legacy_measurement,
            health,
            health_history,
            can_check_in,
            closeout,
            category_name,
            subcategory_name,
            definition,
            version,
            owner_name,
            parent_title,
            parent_result_title,
            progress,
            can_edit,
            can_edit_measurements: can_edit && scope.today <= goal.ends_on,
            results,
            history,
        })
    }

    async fn editable_measurements(
        &self,
        actor: &CompanyContext,
        goal: Option<Uuid>,
    ) -> Result<Vec<EditableMeasurement>, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let rows = sqlx::query_as::<_, EditableRow>(
            "SELECT g.id AS goal_id,r.id AS result_id,g.title AS goal_title,
                    CASE WHEN NOT r.is_goal_measurement THEN r.title END AS result_title,
                    CASE WHEN NOT rollup.active THEN r.measurement END AS measurement,
                    CASE WHEN NOT rollup.active THEN r.current_value END AS current,r.progress,r.revision,
                    g.starts_on, company_requires_progress_date(c,g.goal_type) AS requires_effective_date,
                    CASE WHEN r.measurement IS NULL AND NOT rollup.active THEN legacy.progress_mode END AS legacy_mode,
                    legacy.unit AS legacy_unit, legacy.target AS legacy_target
             FROM goals g JOIN goal_key_results r ON r.company_id=g.company_id AND r.goal_id=g.id
             JOIN companies c ON c.id=g.company_id
             LEFT JOIN legacy_kpi_goal_links legacy ON (legacy.company_id,legacy.goal_id)=(g.company_id,g.id)
             CROSS JOIN LATERAL (
               SELECT EXISTS(SELECT 1 FROM goals c WHERE c.company_id=r.company_id AND c.parent_goal_id=r.goal_id
                    AND (c.parent_result_id=r.id OR (r.is_goal_measurement AND c.parent_result_id IS NULL))
                    AND c.starts_on<=$3) AS active
             ) rollup
             WHERE g.company_id=$1 AND ($2::uuid IS NULL OR g.id=$2)
               AND NOT EXISTS (SELECT 1 FROM goal_closeouts f WHERE f.company_id=g.company_id AND f.goal_id=g.id)
               AND $3 BETWEEN g.starts_on AND g.ends_on
               AND (((r.measurement IS NOT NULL OR legacy.goal_id IS NOT NULL) AND NOT rollup.active AND (EXISTS (
                   SELECT 1 FROM goal_progress_updaters d WHERE d.company_id=r.company_id
                      AND d.goal_id=r.goal_id AND d.key_result_id=r.id AND d.employee_id=$4
               ) OR (NOT EXISTS (SELECT 1 FROM goal_assignment_recipients bulk
                       WHERE bulk.company_id=g.company_id AND bulk.goal_id=g.id)
                   AND legacy.goal_id IS NULL
                   AND (g.owner_id=$4 OR $5 OR EXISTS (
                   SELECT 1 FROM work_assignments w JOIN access_grants a
                     ON a.company_id=w.company_id AND a.branch_id=w.branch_id AND a.role='branch_admin'
                   WHERE w.company_id=g.company_id AND w.employee_id=g.owner_id AND a.membership_id=$6
                     AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
               )))))
                 OR ($2 IS NOT NULL AND ((r.measurement IS NULL AND legacy.goal_id IS NULL) OR rollup.active) AND
                    (g.goal_type<>'individual' OR g.owner_id=$4 OR $5 OR EXISTS (
                       SELECT 1 FROM work_assignments w JOIN access_grants a
                         ON a.company_id=w.company_id AND a.branch_id=w.branch_id AND a.role='branch_admin'
                       WHERE w.company_id=g.company_id AND w.employee_id=g.owner_id AND a.membership_id=$6
                         AND w.starts_on<=$3 AND (w.ends_on IS NULL OR w.ends_on>$3)
                    )))
               )
             ORDER BY lower(g.title),g.id,r.is_goal_measurement DESC,lower(r.title),r.id",
        ).bind(actor.company_id).bind(goal).bind(scope.today).bind(scope.employee_id)
            .bind(actor.policy.can_manage_company()).bind(actor.membership_id).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|row| EditableMeasurement {
                legacy_measurement: match (row.legacy_mode, row.legacy_unit, row.legacy_target) {
                    (Some(mode), Some(unit), Some(target)) => {
                        crate::domain::kpi_check_ins::ProgressMode::from_key(&mode).map(|mode| {
                            crate::application::goals::LegacyGoalMeasurement {
                                mode,
                                unit,
                                target,
                                actual: match &row.current {
                                    Some(Json(MeasureValue::Decimal(actual))) => Some(*actual),
                                    _ => None,
                                },
                            }
                        })
                    }
                    _ => None,
                },
                goal_id: row.goal_id,
                starts_on: row.starts_on,
                today: scope.today,
                requires_effective_date: row.requires_effective_date,
                result_id: row.result_id,
                goal_title: row.goal_title,
                result_title: row.result_title,
                measurement: row.measurement.map(|measurement| measurement.0),
                current: row.current.map(|value| value.0),
                progress: row.progress,
                revision: row.revision,
            })
            .collect())
    }

    async fn list(
        &self,
        actor: &CompanyContext,
        filter: GoalListFilter,
    ) -> Result<GoalList, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        if !actor.policy.can_manage_any_branch() && !actor.policy.has_employee_access() {
            return Err(Error::Forbidden);
        }
        let rows = sqlx::query_as::<_, (Uuid, String, String, String, NaiveDate, NaiveDate, Option<Decimal>, bool, bool, bool, bool, bool, Option<String>, bool)>(
            "SELECT g.id,g.title,e.name,g.goal_type,g.starts_on,g.ends_on,
                    CASE WHEN f.goal_id IS NULL THEN s.progress ELSE (f.snapshot->>'progress')::numeric END,
                    $4 BETWEEN g.starts_on AND g.ends_on AND EXISTS (
                        SELECT 1 FROM goal_key_results k
                        WHERE k.company_id=g.company_id AND k.goal_id=g.id AND (k.measurement IS NOT NULL OR legacy.goal_id IS NOT NULL)
                          AND NOT EXISTS (
                              SELECT 1 FROM goals c WHERE c.company_id=k.company_id AND c.parent_goal_id=k.goal_id
                                AND (c.parent_result_id=k.id OR (k.is_goal_measurement AND c.parent_result_id IS NULL))
                                AND c.starts_on<=$4
                          )
                          AND ((access.owner_or_admin AND NOT EXISTS (
                              SELECT 1 FROM goal_assignment_recipients bulk WHERE bulk.company_id=g.company_id AND bulk.goal_id=g.id
                          ) AND legacy.goal_id IS NULL) OR EXISTS (
                              SELECT 1 FROM goal_progress_updaters d WHERE d.company_id=k.company_id
                                AND d.goal_id=k.goal_id AND d.key_result_id=k.id AND d.employee_id=$2
                          ))
                    ) AS can_update, (access.owner_or_admin AND legacy.goal_id IS NULL AND NOT EXISTS (
                        SELECT 1 FROM goal_assignment_recipients bulk WHERE bulk.company_id=g.company_id AND bulk.goal_id=g.id
                    )),
                    EXISTS (
                        SELECT 1 FROM goals child
                        WHERE child.company_id=g.company_id AND child.parent_goal_id=g.id
                          AND (child.goal_type<>'individual' OR child.owner_id=$2 OR $3 OR EXISTS (
                              SELECT 1 FROM work_assignments w JOIN access_grants a
                                 ON a.company_id=w.company_id AND a.branch_id=w.branch_id AND a.role='branch_admin'
                              WHERE w.company_id=child.company_id AND w.employee_id=child.owner_id
                                AND w.starts_on<=$4 AND (w.ends_on IS NULL OR w.ends_on>$4) AND a.membership_id=$5
                          ))
                    ) AS has_children, f.goal_id IS NOT NULL,
                    EXISTS (SELECT 1 FROM goal_key_results m WHERE m.company_id=g.company_id AND m.goal_id=g.id
                        AND m.is_goal_measurement AND m.contributor_count=0 AND m.measurement->>'type' IN ('boolean','date')),
                    health.status,s.has_reported_progress
             FROM goals g JOIN employees e ON e.company_id=g.company_id AND e.id=g.owner_id
             JOIN goal_progress_summaries s ON s.company_id=g.company_id AND s.goal_id=g.id
             LEFT JOIN legacy_kpi_goal_links legacy ON (legacy.company_id,legacy.goal_id)=(g.company_id,g.id)
             LEFT JOIN goal_closeouts f ON f.company_id=g.company_id AND f.goal_id=g.id
             LEFT JOIN LATERAL (
               SELECT h.status FROM goal_health_check_ins h WHERE h.company_id=g.company_id AND h.goal_id=g.id
               ORDER BY h.id DESC LIMIT 1
             ) health ON true
             CROSS JOIN LATERAL (
               SELECT (g.owner_id IS NOT DISTINCT FROM $2 OR $3 OR EXISTS (
                 SELECT 1 FROM work_assignments w JOIN access_grants a
                   ON a.company_id=w.company_id AND a.branch_id=w.branch_id AND a.role='branch_admin'
                 WHERE w.company_id=g.company_id AND w.employee_id=g.owner_id
                   AND w.starts_on<=$4 AND (w.ends_on IS NULL OR w.ends_on>$4) AND a.membership_id=$5
               )) AS owner_or_admin,
               (coalesce(legacy.reviewer_id=$2,false) OR EXISTS (
                   SELECT 1 FROM goal_assignment_recipients r
                   JOIN goal_assignment_batches b ON (b.company_id,b.id)=(r.company_id,r.batch_id)
                   WHERE (r.company_id,r.goal_id)=(g.company_id,g.id)
                     AND coalesce(r.reviewer_override_id,b.reviewer_id)=$2
               ) OR EXISTS (
                   SELECT 1 FROM goal_progress_updaters d
                   WHERE (d.company_id,d.goal_id)=(g.company_id,g.id) AND d.employee_id=$2
               )) AS assigned_access
             ) access
             WHERE g.company_id=$1 AND (g.goal_type<>'individual' OR access.owner_or_admin OR access.assigned_access)
               AND (NOT $14 OR g.owner_id=$2 OR access.assigned_access)
               AND ($10::text IS NULL OR g.goal_type=$10)
               AND ($11::uuid IS NULL OR g.parent_goal_id=$11)
               AND ($12::uuid IS NULL OR g.cycle_id=$12)
               AND (NOT $13 OR (f.goal_id IS NULL AND g.ends_on<$4))
               AND (NOT $6 OR g.owner_id=$2)
               AND (strpos(lower(g.title),lower($7))>0 OR strpos(lower(e.name),lower($7))>0 OR $7='')
               AND (NOT $8 OR (f.goal_id IS NULL AND $4 BETWEEN g.starts_on AND g.ends_on AND EXISTS (
                   SELECT 1 FROM goal_key_results k WHERE k.company_id=g.company_id AND k.goal_id=g.id
                     AND (k.measurement IS NOT NULL OR legacy.goal_id IS NOT NULL)
                          AND NOT EXISTS (
                              SELECT 1 FROM goals c WHERE c.company_id=k.company_id AND c.parent_goal_id=k.goal_id
                                AND (c.parent_result_id=k.id OR (k.is_goal_measurement AND c.parent_result_id IS NULL))
                                AND c.starts_on<=$4
                          ) AND ((g.owner_id=$2 AND legacy.goal_id IS NULL AND NOT EXISTS (
                         SELECT 1 FROM goal_assignment_recipients bulk WHERE bulk.company_id=g.company_id AND bulk.goal_id=g.id
                     )) OR EXISTS (
                         SELECT 1 FROM goal_progress_updaters d WHERE d.company_id=k.company_id
                           AND d.goal_id=k.goal_id AND d.key_result_id=k.id AND d.employee_id=$2
                     )) AND NOT EXISTS (
                         SELECT 1 FROM goal_progress_updates u WHERE u.company_id=k.company_id
                           AND u.goal_id=k.goal_id AND u.key_result_id=k.id AND u.submitted_on>=$4::date-7
                     )
               )))
             ORDER BY g.ends_on DESC,g.id LIMIT 51 OFFSET $9",
        ).bind(actor.company_id).bind(scope.employee_id).bind(actor.policy.can_manage_company())
            .bind(scope.today).bind(actor.membership_id).bind(filter.mine).bind(filter.search.trim())
            .bind(filter.needs_update).bind(i64::from(filter.offset))
            .bind(filter.goal_type.map(kind_name)).bind(filter.parent_goal_id).bind(filter.cycle_id).bind(filter.needs_closeout).bind(filter.responsibilities).fetch_all(&self.pool).await?;
        let thresholds = health_thresholds(&self.pool, actor.company_id).await?;
        let has_more = rows.len() > 50;
        let items = rows
            .into_iter()
            .take(50)
            .map(
                |(
                    id,
                    title,
                    owner_name,
                    kind,
                    start,
                    end,
                    progress,
                    can_update,
                    can_edit,
                    has_children,
                    closed,
                    manual_only,
                    owner_status,
                    reported,
                )| {
                    let period = GoalPeriod { start, end };
                    let health = active_health(
                        period,
                        scope.today,
                        closed,
                        progress.filter(|_| reported),
                        manual_only,
                        owner_status.as_deref().and_then(HealthStatus::from_key),
                        thresholds,
                    );
                    Ok(GoalListItem {
                        health,
                        id,
                        title,
                        owner_name,
                        goal_type: parse_kind(&kind)?,
                        period: GoalPeriod { start, end },
                        progress,
                        closed,
                        can_update: can_update && !closed,
                        can_edit: can_edit && !closed,
                        has_children,
                    })
                },
            )
            .collect::<Result<_, Error>>()?;
        Ok(GoalList {
            today: scope.today,
            items,
            has_more,
        })
    }

    async fn creation_options(&self, actor: &CompanyContext) -> Result<GoalCreationOptions, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let can_own = actor.policy.has_employee_access();
        if !actor.policy.can_manage_any_branch() && !(can_own && scope.employee_id.is_some()) {
            return Err(Error::Forbidden);
        }
        let rows = sqlx::query_as::<_, (Uuid, String, Option<Uuid>)>(
            "SELECT e.id,e.name,w.branch_id FROM employees e
             LEFT JOIN work_assignments w ON w.company_id=e.company_id AND w.employee_id=e.id
                AND w.starts_on<=$2 AND (w.ends_on IS NULL OR w.ends_on>$2)
             WHERE e.company_id=$1 AND e.active ORDER BY lower(e.name),e.id",
        )
        .bind(actor.company_id)
        .bind(scope.today)
        .fetch_all(&self.pool)
        .await?;
        let employees = rows
            .into_iter()
            .map(|(id, name, branch)| GoalEmployeeChoice {
                id,
                name,
                can_be_owner: admin_for(actor, branch)
                    || (can_own && scope.employee_id == Some(id)),
            })
            .collect();

        let rows = sqlx::query_as::<
            _,
            (
                Uuid,
                String,
                String,
                NaiveDate,
                NaiveDate,
                Json<Vec<(Uuid, String)>>,
            ),
        >(
            "SELECT g.id,g.title,g.goal_type,g.starts_on,g.ends_on,
               coalesce(jsonb_agg(jsonb_build_array(r.id,r.title) ORDER BY r.title,r.id)
                   FILTER (WHERE r.id IS NOT NULL),'[]')
             FROM goals g LEFT JOIN goal_key_results r ON r.company_id=g.company_id
               AND r.goal_id=g.id AND NOT r.is_goal_measurement
             WHERE g.company_id=$1 AND g.goal_type<>'individual' AND g.ends_on>=$2
             GROUP BY g.id ORDER BY lower(g.title),g.id",
        )
        .bind(actor.company_id)
        .bind(scope.today)
        .fetch_all(&self.pool)
        .await?;
        let parents = rows
            .into_iter()
            .map(|(id, title, kind, start, end, Json(results))| {
                Ok(GoalParentChoice {
                    id,
                    title,
                    goal_type: parse_kind(&kind)?,
                    period: GoalPeriod { start, end },
                    results,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(GoalCreationOptions {
            categories: super::settings::goal_categories(&self.pool, actor.company_id).await?,
            employee_id: scope.employee_id,
            employees,
            parents,
        })
    }

    async fn summary(&self, actor: &CompanyContext, id: Uuid) -> Result<GoalSummary, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let goal = goal_scope(&self.pool, actor.company_id, id, scope.today).await?;
        if goal.kind()? == GoalType::Individual
            && scope.employee_id != Some(goal.owner_id)
            && !admin_for(actor, goal.owner_branch)
        {
            return Err(Error::NotFound);
        }
        let (progress, contributor_count) = sqlx::query_as(
            "SELECT progress,contributor_count FROM goal_progress_summaries WHERE company_id=$1 AND goal_id=$2",
        ).bind(actor.company_id).bind(id).fetch_one(&self.pool).await?;
        Ok(GoalSummary {
            goal_id: id,
            progress,
            contributor_count,
        })
    }
}

impl GoalWriteRepository for PostgresGoals {
    async fn save_health_settings(
        &self,
        actor: &CompanyContext,
        settings: HealthThresholds,
    ) -> Result<(), Error> {
        if !actor.policy.can_manage_company() {
            return Err(Error::Forbidden);
        }
        actor_scope(&self.pool, actor).await?;
        if !settings.valid() {
            return Err(Error::Invalid);
        }
        sqlx::query("UPDATE companies SET goal_health_on_track_gap=$2,goal_health_at_risk_gap=$3 WHERE id=$1")
            .bind(actor.company_id).bind(settings.on_track_gap).bind(settings.at_risk_gap).execute(&self.pool).await?;
        Ok(())
    }

    async fn check_in(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        status: Option<HealthStatus>,
        note: String,
    ) -> Result<(), Error> {
        let note = note.trim();
        if (status.is_some() && note.is_empty()) || note.chars().count() > 4000 {
            return Err(Error::Invalid);
        }
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let scope = actor_scope(&mut *tx, actor).await?;
        let goal = goal_scope(&mut *tx, company, id, scope.today).await?;
        let owns_goal =
            actor.policy.has_employee_access() && scope.employee_id == Some(goal.owner_id);
        if !owns_goal && !admin_for(actor, goal.owner_branch) {
            return Err(Error::Forbidden);
        }
        ensure_open(&mut tx, company, id).await?;
        if !goal.period().includes(scope.today) {
            return Err(Error::OutsidePeriod);
        }
        sqlx::query(
            "INSERT INTO goal_health_check_ins(company_id,goal_id,actor_membership_id,status,note)
                     VALUES($1,$2,$3,$4,$5)",
        )
        .bind(company)
        .bind(id)
        .bind(actor.membership_id)
        .bind(status.map(HealthStatus::key))
        .bind(note)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    async fn create_cycle(
        &self,
        actor: &CompanyContext,
        name: String,
        period: GoalPeriod,
    ) -> Result<(), Error> {
        actor_scope(&self.pool, actor).await?;
        if !actor.policy.can_manage_company() {
            return Err(Error::Forbidden);
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 || period.end < period.start {
            return Err(Error::Invalid);
        }
        let result = sqlx::query("INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on) VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING")
            .bind(Uuid::new_v4()).bind(actor.company_id).bind(name).bind(period.start).bind(period.end)
            .execute(&self.pool).await?;
        if result.rows_affected() == 0 {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    async fn archive_cycle(&self, actor: &CompanyContext, id: Uuid) -> Result<(), Error> {
        if !actor.policy.can_manage_company() {
            return Err(Error::Forbidden);
        }
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, actor.company_id).await?;
        actor_scope(&mut *tx, actor).await?;
        let result =
            sqlx::query("UPDATE goal_cycles SET archived=true WHERE company_id=$1 AND id=$2")
                .bind(actor.company_id)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        if result.rows_affected() == 0 {
            return Err(Error::NotFound);
        }
        tx.commit().await?;
        Ok(())
    }

    async fn close(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        outcome: GoalOutcome,
        note: String,
    ) -> Result<(), Error> {
        let note = note.trim();
        if note.chars().count() > 4000
            || (matches!(outcome, GoalOutcome::Dropped) && note.is_empty())
        {
            return Err(Error::Invalid);
        }
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let scope = actor_scope(&mut *tx, actor).await?;
        let goal = goal_scope(&mut *tx, company, id, scope.today).await?;
        if !admin_for(actor, goal.owner_branch) && scope.employee_id != Some(goal.owner_id) {
            return Err(Error::Forbidden);
        }
        ensure_open(&mut tx, company, id).await?;
        let pending = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM goal_creation_requests WHERE company_id=$1 AND status='pending'
                   AND workflow IN ('goal_edit','goal_progress') AND definition->>'goal_id'=$2::uuid::text)",
        ).bind(company).bind(id).fetch_one(&mut *tx).await?;
        if pending {
            return Err(Error::CloseoutConflict);
        }
        refresh_ancestors(&mut tx, company, id, scope.today).await?;
        sqlx::query(
            "INSERT INTO goal_closeouts(company_id,goal_id,actor_membership_id,outcome,note,snapshot)
             SELECT g.company_id,g.id,$3,$4,$5,jsonb_build_object(
                'definition',v.definition,'progress',s.progress,
                'results',COALESCE((SELECT jsonb_agg(jsonb_build_object(
                   'id',r.id,'title',r.title,'measurement',r.measurement,'progress',r.progress,
                   'current_value',r.current_value,'from_children',r.contributor_count > 0) ORDER BY r.id)
                 FROM goal_key_results r WHERE r.company_id=g.company_id AND r.goal_id=g.id),'[]'::jsonb))
             FROM goals g JOIN goal_versions v ON v.company_id=g.company_id AND v.goal_id=g.id AND v.version=g.approved_version
               JOIN goal_progress_summaries s ON s.company_id=g.company_id AND s.goal_id=g.id
             WHERE g.company_id=$1 AND g.id=$2",
        ).bind(company).bind(id).bind(actor.membership_id).bind(outcome.key()).bind(note).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn create_approved(
        &self,
        actor: &CompanyContext,
        definition: GoalDefinition,
    ) -> Result<Uuid, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, actor.company_id).await?;
        let id = insert_goal(&mut tx, actor, &scope, definition).await?;
        tx.commit().await?;
        Ok(id)
    }

    async fn record_approved(
        &self,
        actor: &CompanyContext,
        update: RecordProgress,
    ) -> Result<i64, Error> {
        let scope = actor_scope(&self.pool, actor).await?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        lock_company(&mut tx, company).await?;
        let revision = apply_progress(&mut tx, actor, &scope, scope.today, update).await?;
        tx.commit().await?;
        Ok(revision)
    }
}

/// Update a bulk-managed standalone measurement inside its target approval transaction.
pub(super) async fn apply_assigned_target(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    goal: Uuid,
    author: Uuid,
    today: NaiveDate,
    expected_version: i64,
    target: Decimal,
) -> Result<(), Error> {
    ensure_open(tx, company, goal).await?;
    let (version, Json(mut definition), result, current): (i64, Json<GoalDefinition>, Uuid, Option<Json<MeasureValue>>) =
        sqlx::query_as(
            "SELECT g.approved_version,v.definition,r.id,r.current_value
             FROM goals g JOIN goal_versions v ON (v.company_id,v.goal_id,v.version)=(g.company_id,g.id,g.approved_version)
             JOIN goal_key_results r ON (r.company_id,r.goal_id)=(g.company_id,g.id) AND r.is_goal_measurement
             WHERE g.company_id=$1 AND g.id=$2",
        ).bind(company).bind(goal).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?;
    if version != expected_version {
        return Err(Error::VersionConflict);
    }
    let Some(measurement @ Measurement::Numeric { .. }) = definition.measurement.as_mut() else {
        return Err(Error::Invalid);
    };
    if let Measurement::Numeric { target: saved, .. } = measurement {
        *saved = target;
    }
    measurement.validate().map_err(Error::Measurement)?;
    let progress = match current {
        Some(actual) => measure_progress(measurement, &actual.0)
            .map_err(Error::Measurement)?
            .percent(),
        None => Decimal::ZERO,
    };
    sqlx::query(
        "UPDATE goal_key_results SET measurement=$4,manual_progress=$5,revision=revision+1
                 WHERE company_id=$1 AND goal_id=$2 AND id=$3",
    )
    .bind(company)
    .bind(goal)
    .bind(result)
    .bind(Json(measurement))
    .bind(progress)
    .execute(&mut **tx)
    .await?;
    let next = version + 1;
    sqlx::query(
        "INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition)
                 VALUES($1,$2,$3,$4,$5)",
    )
    .bind(company)
    .bind(goal)
    .bind(next)
    .bind(author)
    .bind(Json(definition))
    .execute(&mut **tx)
    .await?;
    sqlx::query("UPDATE goals SET approved_version=$3 WHERE company_id=$1 AND id=$2")
        .bind(company)
        .bind(goal)
        .bind(next)
        .execute(&mut **tx)
        .await?;
    refresh_ancestors(tx, company, goal, today).await?;
    Ok(())
}
