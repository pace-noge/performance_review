use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        goal_assignments::BulkGoalError,
        legacy_kpi_migration::{
            LegacyKpiPreviewRepository, LegacyKpiStatus, MigrationPreview, MigrationPreviewItem,
            OverlapCandidate,
        },
    },
    domain::kpi_check_ins::ProgressMode,
};

use super::goal_assignments::current_admin;

pub struct PostgresLegacyKpiMigration {
    pool: PgPool,
}

impl PostgresLegacyKpiMigration {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct PreviewRow {
    kpi_id: Uuid,
    name: String,
    employee_id: Option<Uuid>,
    employee_name: Option<String>,
    branch_id: Option<Uuid>,
    branch_name: Option<String>,
    status: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    unit: String,
    target: Decimal,
    actual: Option<String>,
    progress_mode: String,
    check_in_count: i64,
    pending_target_revision_id: Option<Uuid>,
    linked_goal_id: Option<Uuid>,
    overlap_ids: Vec<Uuid>,
    overlap_titles: Vec<String>,
    overlap_starts: Vec<NaiveDate>,
    overlap_ends: Vec<NaiveDate>,
}

impl TryFrom<PreviewRow> for MigrationPreviewItem {
    type Error = BulkGoalError;

    fn try_from(row: PreviewRow) -> Result<Self, Self::Error> {
        let status = match row.status.as_str() {
            "draft" => LegacyKpiStatus::Draft,
            "active" => LegacyKpiStatus::Cleared,
            "pending" => LegacyKpiStatus::PendingApproval,
            "rejected" => LegacyKpiStatus::Rejected,
            _ => {
                return Err(BulkGoalError::Storage(
                    "invalid legacy KPI branch state".into(),
                ));
            }
        };
        let actual = row
            .actual
            .as_deref()
            .map(Decimal::from_str_exact)
            .transpose()
            .map_err(|error| BulkGoalError::Storage(error.into()))?;
        let mode = ProgressMode::from_key(&row.progress_mode)
            .ok_or_else(|| BulkGoalError::Storage("invalid legacy KPI progress mode".into()))?;
        let overlaps = row
            .overlap_ids
            .into_iter()
            .zip(row.overlap_titles)
            .zip(row.overlap_starts.into_iter().zip(row.overlap_ends))
            .map(
                |((goal_id, title), (starts_on, ends_on))| OverlapCandidate {
                    goal_id,
                    title,
                    starts_on,
                    ends_on,
                },
            )
            .collect();
        Ok(Self {
            kpi_id: row.kpi_id,
            name: row.name,
            employee_id: row.employee_id,
            employee_name: row.employee_name,
            branch_id: row.branch_id,
            branch_name: row.branch_name,
            status,
            starts_on: row.starts_on,
            ends_on: row.ends_on,
            unit: row.unit,
            target: row.target,
            actual,
            mode,
            check_in_count: row.check_in_count,
            pending_target_revision_id: row.pending_target_revision_id,
            linked_goal_id: row.linked_goal_id,
            overlaps,
        })
    }
}

impl LegacyKpiPreviewRepository for PostgresLegacyKpiMigration {
    async fn preview(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<MigrationPreview, BulkGoalError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .execute(&mut *tx)
            .await?;
        current_admin(&mut tx, actor).await?;
        let rows = sqlx::query_as::<_,PreviewRow>(
            "WITH page AS (
               SELECT k.company_id,k.id AS kpi_id,k.name,a.employee_id,a.branch_id,
                      k.starts_on,k.ends_on,k.unit,k.progress_mode,
                      coalesce(a.target_override,k.default_target) AS target
               FROM kpis k LEFT JOIN kpi_assignments a ON (a.company_id,a.kpi_id)=(k.company_id,k.id)
               WHERE k.company_id=$1
               ORDER BY lower(k.name),k.id,a.employee_id LIMIT 51 OFFSET $2
             )
             SELECT p.*,e.name AS employee_name,b.name AS branch_name,
                    coalesce(r.status,'draft') AS status,
                    totals.check_in_count,
                    CASE WHEN p.progress_mode='accumulate' THEN totals.total ELSE latest.actual END AS actual,
                    t.id AS pending_target_revision_id,m.goal_id AS linked_goal_id,
                    candidates.ids AS overlap_ids,candidates.titles AS overlap_titles,
                    candidates.starts AS overlap_starts,candidates.ends AS overlap_ends
             FROM page p
             LEFT JOIN employees e ON (e.company_id,e.id)=(p.company_id,p.employee_id)
             LEFT JOIN branches b ON (b.company_id,b.id)=(p.company_id,p.branch_id)
             LEFT JOIN kpi_branch_requests r ON (r.company_id,r.kpi_id,r.branch_id)=(p.company_id,p.kpi_id,p.branch_id)
             LEFT JOIN kpi_target_revisions t ON (t.company_id,t.kpi_id,t.employee_id)=(p.company_id,p.kpi_id,p.employee_id)
                  AND t.status='pending'
             LEFT JOIN legacy_kpi_goal_links m ON (m.company_id,m.kpi_id,m.employee_id)=(p.company_id,p.kpi_id,p.employee_id)
             CROSS JOIN LATERAL (
               SELECT count(*) AS check_in_count,sum(c.actual)::text AS total
               FROM kpi_check_ins c WHERE (c.company_id,c.kpi_id,c.employee_id)=(p.company_id,p.kpi_id,p.employee_id)
             ) totals
             LEFT JOIN LATERAL (
               SELECT c.actual::text AS actual FROM kpi_check_ins c
               WHERE (c.company_id,c.kpi_id,c.employee_id)=(p.company_id,p.kpi_id,p.employee_id)
                 AND p.progress_mode='latest_value'
               ORDER BY c.effective_on DESC,c.id DESC LIMIT 1
             ) latest ON true
             CROSS JOIN LATERAL (
               SELECT coalesce(array_agg(candidate.id ORDER BY candidate.starts_on,candidate.id),'{}') AS ids,
                      coalesce(array_agg(candidate.title ORDER BY candidate.starts_on,candidate.id),'{}') AS titles,
                      coalesce(array_agg(candidate.starts_on ORDER BY candidate.starts_on,candidate.id),'{}') AS starts,
                      coalesce(array_agg(candidate.ends_on ORDER BY candidate.starts_on,candidate.id),'{}') AS ends
               FROM (
                 SELECT g.id,g.title,g.starts_on,g.ends_on FROM goals g
                 WHERE g.company_id=p.company_id AND g.owner_id=p.employee_id AND g.goal_type='individual'
                   AND g.starts_on<=p.ends_on AND g.ends_on>=p.starts_on
                   AND lower(trim(g.title))=lower(trim(p.name))
                   AND r.status='active' AND m.goal_id IS NULL
                   AND NOT EXISTS(SELECT 1 FROM legacy_kpi_goal_links used WHERE (used.company_id,used.goal_id)=(g.company_id,g.id))
                 ORDER BY g.starts_on,g.id LIMIT 10
               ) candidate
             ) candidates
             ORDER BY lower(p.name),p.kpi_id,p.employee_id",
        ).bind(actor.company_id).bind(i64::from(offset)).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        let has_more = rows.len() > 50;
        let items = rows
            .into_iter()
            .take(50)
            .map(TryInto::try_into)
            .collect::<Result<_, _>>()?;
        Ok(MigrationPreview { items, has_more })
    }
}

#[derive(sqlx::FromRow)]
struct ImportSource {
    title: String,
    description: String,
    unit: String,
    starts_on: NaiveDate,
    ends_on: NaiveDate,
    target: Decimal,
    progress_mode: String,
    reviewer_id: Option<Uuid>,
    status: Option<String>,
    pending_target: bool,
    today: NaiveDate,
}

#[derive(sqlx::FromRow)]
struct SourceCheckIn {
    id: i64,
    author_id: Uuid,
    actual: Decimal,
    effective_on: NaiveDate,
    submitted_on: NaiveDate,
    recorded_at: chrono::DateTime<chrono::Utc>,
    note: Option<String>,
}

impl crate::application::legacy_kpi_migration::LegacyKpiImportRepository
    for PostgresLegacyKpiMigration
{
    async fn import_cleared(
        &self,
        actor: &CompanyContext,
        input: crate::application::legacy_kpi_migration::ImportClearedKpi,
    ) -> Result<crate::application::legacy_kpi_migration::ImportedKpi, BulkGoalError> {
        use crate::{
            application::{
                goals::{GoalDefinition, GoalWriteError, KeyResultDefinition},
                legacy_kpi_migration::ImportedKpi,
            },
            domain::goals::{GoalPeriod, GoalType, MeasureValue},
        };
        use sqlx::types::Json;

        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        super::postgres_transactions::lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        let source=sqlx::query_as::<_,ImportSource>(
            "SELECT k.name AS title,k.description,k.unit,k.starts_on,k.ends_on,
                    coalesce(a.target_override,k.default_target) AS target,k.progress_mode,
                    coalesce(a.reviewer_override_id,k.reviewer_id) AS reviewer_id,r.status,
                    EXISTS (SELECT 1 FROM kpi_target_revisions t
                      WHERE (t.company_id,t.kpi_id,t.employee_id)=(a.company_id,a.kpi_id,a.employee_id)
                        AND t.status='pending') AS pending_target,
                    (now() AT TIME ZONE c.time_zone)::date AS today
             FROM kpi_assignments a JOIN kpis k ON (k.company_id,k.id)=(a.company_id,a.kpi_id)
             JOIN companies c ON c.id=a.company_id
             LEFT JOIN kpi_branch_requests r ON (r.company_id,r.kpi_id,r.branch_id)=(a.company_id,a.kpi_id,a.branch_id)
             WHERE a.company_id=$1 AND a.kpi_id=$2 AND a.employee_id=$3
             FOR UPDATE OF a",
        ).bind(company).bind(input.kpi_id).bind(input.employee_id)
        .fetch_optional(&mut *tx).await?.ok_or(BulkGoalError::NotFound)?;
        let existing=sqlx::query_as::<_,(Uuid,Decimal,Option<Decimal>,i64)>(
            "SELECT l.goal_id,l.target,l.actual,(SELECT count(*) FROM legacy_kpi_check_in_links h
                WHERE (h.company_id,h.kpi_id,h.employee_id)=(l.company_id,l.kpi_id,l.employee_id))
             FROM legacy_kpi_goal_links l WHERE l.company_id=$1 AND l.kpi_id=$2 AND l.employee_id=$3",
        ).bind(company).bind(input.kpi_id).bind(input.employee_id).fetch_optional(&mut *tx).await?;
        let mode = ProgressMode::from_key(&source.progress_mode)
            .ok_or_else(|| BulkGoalError::Storage("invalid legacy KPI progress mode".into()))?;
        let configured = input
            .scoring
            .map(|scoring| scoring.measurement(source.target, mode, &source.unit))
            .transpose()?;
        if let Some((goal_id, target, actual, check_in_count)) = existing {
            if input
                .existing_goal_id
                .is_some_and(|requested| requested != goal_id)
            {
                return Err(BulkGoalError::Conflict);
            }
            if let Some(requested) = &configured {
                let saved = sqlx::query_scalar::<_, Json<crate::domain::goals::Measurement>>(
                    "SELECT measurement FROM goal_key_results
                     WHERE company_id=$1 AND goal_id=$2 AND is_goal_measurement AND measurement IS NOT NULL",
                )
                .bind(company)
                .bind(goal_id)
                .fetch_optional(&mut *tx)
                .await?;
                if saved.as_ref().map(|value| &value.0) != Some(requested) {
                    return Err(BulkGoalError::Conflict);
                }
            }
            tx.commit().await?;
            return Ok(ImportedKpi {
                goal_id,
                target,
                actual,
                check_in_count,
            });
        }
        if source.status.as_deref() != Some("active") || source.pending_target {
            return Err(BulkGoalError::LegacyMigrationBlocked);
        }
        if input.existing_goal_id.is_none() && !input.confirm_new_goal {
            let overlap = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM goals WHERE company_id=$1 AND owner_id=$2
                 AND goal_type='individual' AND starts_on<=$4 AND ends_on>=$3
                 AND lower(trim(title))=lower(trim($5)))",
            )
            .bind(company)
            .bind(input.employee_id)
            .bind(source.starts_on)
            .bind(source.ends_on)
            .bind(&source.title)
            .fetch_one(&mut *tx)
            .await?;
            if overlap {
                return Err(BulkGoalError::LegacyOverlap);
            }
        }
        let check_ins=sqlx::query_as::<_,SourceCheckIn>(
            "SELECT h.id,h.author_id,h.actual,h.effective_on,(h.recorded_at AT TIME ZONE c.time_zone)::date AS submitted_on,
                    h.recorded_at,h.note FROM kpi_check_ins h JOIN companies c ON c.id=h.company_id
             WHERE h.company_id=$1 AND h.kpi_id=$2 AND h.employee_id=$3 ORDER BY h.id",
        ).bind(company).bind(input.kpi_id).bind(input.employee_id).fetch_all(&mut *tx).await?;
        let (goal, result, measurement, initial_revision) =
            if let Some(goal) = input.existing_goal_id {
                let (result, measurement, revision) =
                    compatible_destination(&mut tx, company, input, &source, mode, goal).await?;
                (goal, result, Some(measurement), revision)
            } else {
                let goal = super::goals::insert_goal_record(
                    &mut tx,
                    company,
                    actor.membership_id,
                    source.today,
                    GoalDefinition {
                        title: source.title.clone(),
                        description: source.description,
                        owner_id: input.employee_id,
                        goal_type: GoalType::Individual,
                        period: GoalPeriod {
                            start: source.starts_on,
                            end: source.ends_on,
                        },
                        cycle_id: None,
                        classification: None,
                        measurement: configured.clone(),
                        updater_employee_ids: Vec::new(),
                        repeat: None,
                        alignment: None,
                        results: if configured.is_some() {
                            Vec::new()
                        } else {
                            vec![KeyResultDefinition {
                                title: source.title.clone(),
                                measurement: None,
                                updater_employee_id: None,
                                updater_employee_ids: Vec::new(),
                            }]
                        },
                    },
                    false,
                )
                .await
                .map_err(|error| match error {
                    GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
                    other => BulkGoalError::Storage(
                        format!("could not materialize legacy Goal: {other:?}").into(),
                    ),
                })?;
                let result: Uuid = sqlx::query_scalar(
                    "SELECT id FROM goal_key_results WHERE company_id=$1 AND goal_id=$2",
                )
                .bind(company)
                .bind(goal)
                .fetch_one(&mut *tx)
                .await?;
                (goal, result, configured, 0)
            };
        sqlx::query(
            "INSERT INTO goal_progress_updaters(company_id,goal_id,key_result_id,employee_id)
                     SELECT $1,$2,$3,updater_id FROM kpi_progress_updaters
                     WHERE company_id=$1 AND kpi_id=$4 AND employee_id=$5 ON CONFLICT DO NOTHING",
        )
        .bind(company)
        .bind(goal)
        .bind(result)
        .bind(input.kpi_id)
        .bind(input.employee_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("INSERT INTO legacy_kpi_goal_links(company_id,kpi_id,employee_id,goal_id,linked_by,reviewer_id,unit,target,progress_mode)
                     VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)")
            .bind(company).bind(input.kpi_id).bind(input.employee_id).bind(goal).bind(actor.membership_id)
            .bind(source.reviewer_id).bind(&source.unit).bind(source.target).bind(mode.key()).execute(&mut *tx).await?;

        let invalid_measurement = || {
            if input.scoring.is_some() {
                BulkGoalError::LegacyInvalidScoring
            } else {
                BulkGoalError::LegacyIncompatibleGoal
            }
        };
        let mut accumulated = Decimal::ZERO;
        let mut latest = None;
        for (index, entry) in check_ins.iter().enumerate() {
            let revision = initial_revision + index as i64 + 1;
            let change = (mode == ProgressMode::Accumulate)
                .then_some(Json(MeasureValue::Decimal(entry.actual)));
            let value = if change.is_some() {
                accumulated = accumulated.checked_add(entry.actual).ok_or_else(|| {
                    BulkGoalError::Storage("legacy accumulated actual out of range".into())
                })?;
                accumulated
            } else {
                entry.actual
            };
            if let Some(measurement) = &measurement {
                crate::domain::goals::measure_progress(measurement, &MeasureValue::Decimal(value))
                    .map_err(|_| invalid_measurement())?;
            }
            if latest.is_none_or(|(day, _)| entry.effective_on >= day) {
                latest = Some((entry.effective_on, value));
            }
            sqlx::query("INSERT INTO goal_progress_updates(company_id,goal_id,key_result_id,revision,
                            legacy_author_employee_id,submitted_on,recorded_at,value,note,change_value,effective_date)
                         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)")
                .bind(company).bind(goal).bind(result).bind(revision).bind(entry.author_id)
                .bind(entry.submitted_on).bind(entry.recorded_at).bind(Json(MeasureValue::Decimal(value)))
                .bind(entry.note.as_deref().unwrap_or_default()).bind(change).bind(entry.effective_on)
                .execute(&mut *tx).await?;
            sqlx::query("INSERT INTO legacy_kpi_check_in_links(company_id,kpi_id,employee_id,source_check_in_id,goal_id,key_result_id,revision)
                         VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(company).bind(input.kpi_id).bind(input.employee_id).bind(entry.id)
                .bind(goal).bind(result).bind(revision).execute(&mut *tx).await?;
        }
        let actual = latest.map(|(_, value)| {
            if mode == ProgressMode::Accumulate {
                accumulated
            } else {
                value
            }
        });
        let progress = match (&measurement, actual) {
            (Some(measurement), Some(actual)) => Some(
                crate::domain::goals::measure_progress(measurement, &MeasureValue::Decimal(actual))
                    .map_err(|_| invalid_measurement())?
                    .percent(),
            ),
            (Some(_), None) => Some(Decimal::ZERO),
            (None, _) => None,
        };
        sqlx::query(
            "UPDATE goal_key_results SET revision=$4,current_value=$5,current_effective_date=$6,manual_progress=$7
                     WHERE company_id=$1 AND goal_id=$2 AND id=$3",
        )
        .bind(company)
        .bind(goal)
        .bind(result)
        .bind(initial_revision + check_ins.len() as i64)
        .bind(actual.map(|value| Json(MeasureValue::Decimal(value))))
        .bind(latest.map(|(day, _)| day))
        .bind(progress)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE legacy_kpi_goal_links SET actual=$4 WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3")
            .bind(company).bind(input.kpi_id).bind(input.employee_id).bind(actual).execute(&mut *tx).await?;
        if measurement.is_some() {
            super::goals::refresh_ancestors(&mut tx, company, goal, source.today)
                .await
                .map_err(|error| match error {
                    GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
                    _ => BulkGoalError::LegacyIncompatibleGoal,
                })?;
        }
        tx.commit().await?;
        Ok(ImportedKpi {
            goal_id: goal,
            target: source.target,
            actual,
            check_in_count: check_ins.len() as i64,
        })
    }
}

pub(super) async fn ensure_unlinked(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    company: Uuid,
    kpi: Uuid,
    employee: Uuid,
) -> Result<(), crate::application::kpis::KpiError> {
    let linked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM legacy_kpi_goal_links WHERE company_id=$1 AND kpi_id=$2 AND employee_id=$3)",
    )
    .bind(company).bind(kpi).bind(employee).fetch_one(&mut **tx).await?;
    if linked {
        return Err(crate::application::kpis::KpiError::Conflict);
    }
    Ok(())
}

async fn compatible_destination(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    company: Uuid,
    input: crate::application::legacy_kpi_migration::ImportClearedKpi,
    source: &ImportSource,
    mode: ProgressMode,
    goal: Uuid,
) -> Result<(Uuid, crate::domain::goals::Measurement, i64), BulkGoalError> {
    use crate::domain::goals::{Measurement, NumericKind, ProgressUpdateMethod};
    use sqlx::types::Json;

    let (result, Json(measurement), revision, has_history): (Uuid, Json<Measurement>, i64, bool) =
        sqlx::query_as(
            "SELECT r.id,r.measurement,r.revision,(r.current_value IS NOT NULL OR EXISTS(
                 SELECT 1 FROM goal_progress_updates p WHERE (p.company_id,p.goal_id)=(g.company_id,g.id)
             )) FROM goals g JOIN goal_key_results r ON (r.company_id,r.goal_id)=(g.company_id,g.id)
             WHERE g.company_id=$1 AND g.id=$2 AND g.owner_id=$3 AND g.goal_type='individual'
               AND g.starts_on=$4 AND g.ends_on=$5 AND r.is_goal_measurement AND r.measurement IS NOT NULL
               AND NOT EXISTS(SELECT 1 FROM goal_key_results extra WHERE (extra.company_id,extra.goal_id)=(g.company_id,g.id) AND extra.id<>r.id)
               AND NOT EXISTS(SELECT 1 FROM goals child WHERE child.company_id=g.company_id AND child.parent_goal_id=g.id)
               AND NOT EXISTS(SELECT 1 FROM goal_closeouts c WHERE (c.company_id,c.goal_id)=(g.company_id,g.id))
               AND NOT EXISTS(SELECT 1 FROM legacy_kpi_goal_links l WHERE (l.company_id,l.goal_id)=(g.company_id,g.id))
               AND NOT EXISTS(SELECT 1 FROM goal_assignment_recipients a WHERE (a.company_id,a.goal_id)=(g.company_id,g.id))
               AND NOT EXISTS(SELECT 1 FROM goal_creation_requests p WHERE p.company_id=g.company_id
                    AND p.status='pending' AND p.definition->>'goal_id'=g.id::text)
               AND NOT EXISTS(SELECT 1 FROM goal_progress_updaters u
                  WHERE (u.company_id,u.goal_id)=(g.company_id,g.id)
                    AND NOT EXISTS(SELECT 1 FROM kpi_progress_updaters k
                      WHERE k.company_id=$1 AND k.kpi_id=$6 AND k.employee_id=$3 AND k.updater_id=u.employee_id))
             FOR UPDATE OF g,r",
        )
        .bind(company).bind(goal).bind(input.employee_id).bind(source.starts_on).bind(source.ends_on)
        .bind(input.kpi_id).fetch_optional(&mut **tx).await?.ok_or(BulkGoalError::LegacyIncompatibleGoal)?;
    let Measurement::Numeric {
        kind,
        target,
        update_method,
        baseline,
        ..
    } = &measurement
    else {
        return Err(BulkGoalError::LegacyIncompatibleGoal);
    };
    let same_scale = match kind {
        NumericKind::Number => true,
        NumericKind::Percentage => matches!(
            source.unit.trim().to_ascii_lowercase().as_str(),
            "%" | "percent" | "percentage"
        ),
        _ => false,
    };
    let same_mode = match mode {
        ProgressMode::LatestValue => *update_method == ProgressUpdateMethod::SetCurrentValue,
        ProgressMode::Accumulate => {
            *update_method == ProgressUpdateMethod::AddChange && baseline.is_zero()
        }
    };
    if !same_scale || !same_mode || *target != source.target || measurement.validate().is_err() {
        return Err(BulkGoalError::LegacyIncompatibleGoal);
    }
    if has_history {
        return Err(BulkGoalError::LegacyHistoryConflict);
    }
    Ok((result, measurement, revision))
}

impl crate::application::legacy_kpi_migration::LegacyKpiScoringRepository
    for PostgresLegacyKpiMigration
{
    async fn configure_scoring(
        &self,
        actor: &CompanyContext,
        goal_id: Uuid,
        scoring: crate::application::legacy_kpi_migration::LegacyKpiScoring,
    ) -> Result<(), BulkGoalError> {
        use crate::application::goals::GoalWriteError;

        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        super::postgres_transactions::lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        let (target, unit, mode, today): (Decimal, String, String, NaiveDate) = sqlx::query_as(
            "SELECT l.target,l.unit,l.progress_mode,(now() AT TIME ZONE c.time_zone)::date
             FROM legacy_kpi_goal_links l JOIN companies c ON c.id=l.company_id
             WHERE l.company_id=$1 AND l.goal_id=$2",
        )
        .bind(company)
        .bind(goal_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(BulkGoalError::NotFound)?;
        let mode = ProgressMode::from_key(&mode)
            .ok_or_else(|| BulkGoalError::Storage("invalid legacy KPI progress mode".into()))?;
        let measurement = scoring.measurement(target, mode, &unit)?;
        super::goals::imported_progress::enable_scoring(
            &mut tx,
            company,
            goal_id,
            actor.membership_id,
            today,
            measurement,
        )
        .await
        .map_err(|error| match error {
            GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
            GoalWriteError::NotFound => BulkGoalError::NotFound,
            GoalWriteError::CloseoutConflict => BulkGoalError::LegacyMigrationBlocked,
            GoalWriteError::VersionConflict => BulkGoalError::Conflict,
            _ => BulkGoalError::LegacyInvalidScoring,
        })?;
        tx.commit().await?;
        Ok(())
    }
}

impl crate::application::legacy_kpi_migration::LegacyKpiCycleRepository
    for PostgresLegacyKpiMigration
{
    async fn assign_cycle(
        &self,
        actor: &CompanyContext,
        goal_id: Uuid,
        cycle_id: Uuid,
    ) -> Result<(), BulkGoalError> {
        use crate::application::goals::GoalWriteError;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        super::postgres_transactions::lock_company(&mut tx, company).await?;
        current_admin(&mut tx, actor).await?;
        let imported: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legacy_kpi_goal_links WHERE company_id=$1 AND goal_id=$2)",
        )
        .bind(company)
        .bind(goal_id)
        .fetch_one(&mut *tx)
        .await?;
        if !imported {
            return Err(BulkGoalError::NotFound);
        }
        super::goals::imported_progress::assign_cycle(
            &mut tx,
            company,
            goal_id,
            actor.membership_id,
            cycle_id,
        )
        .await
        .map_err(|error| match error {
            GoalWriteError::Storage(error) => BulkGoalError::Storage(error),
            GoalWriteError::NotFound => BulkGoalError::NotFound,
            GoalWriteError::CloseoutConflict => BulkGoalError::LegacyMigrationBlocked,
            _ => BulkGoalError::LegacyInvalidCycle,
        })?;
        tx.commit().await?;
        Ok(())
    }
}
