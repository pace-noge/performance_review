use chrono::NaiveDate;
use employee_performance::{
    application::{
        access::require_company,
        goal_assignments::{BulkGoalError, read_draft, save_draft},
    },
    domain::{
        goal_assignments::{BulkGoalDraft, BulkGoalIssue, Recipient},
        goals::{Direction, GoalPeriod, Measurement, NumericKind, ProgressUpdateMethod},
    },
    infrastructure::{access::PostgresAccess, goal_assignments::PostgresGoalAssignments},
};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

fn draft(assignee: Uuid, reviewer: Uuid) -> BulkGoalDraft {
    BulkGoalDraft {
        alignment: None,
        cycle_id: None,
        title: " Resolve tickets ".into(),
        description: "Monthly service standard".into(),
        period: GoalPeriod {
            start: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
            end: NaiveDate::from_ymd_opt(2027, 1, 31).unwrap(),
        },
        measurement: Measurement::Numeric {
            kind: NumericKind::Number,
            update_method: ProgressUpdateMethod::AddChange,
            direction: Direction::Increase,
            baseline: Decimal::ZERO,
            target: Decimal::new(10050, 2),
        },
        reviewer_id: Some(reviewer),
        recipients: vec![
            Recipient {
                employee_id: assignee,
                target_override: Some(Decimal::new(8050, 2)),
                reviewer_override_id: None,
                updater_ids: Some(vec![]),
            },
            Recipient {
                employee_id: reviewer,
                target_override: None,
                reviewer_override_id: Some(reviewer),
                updater_ids: None,
            },
        ],
    }
}

#[test]
fn bulk_targets_follow_goal_validation_and_allow_empty_updaters() {
    let assignee = Uuid::from_u128(1);
    let reviewer = Uuid::from_u128(2);
    let mut draft = draft(assignee, reviewer);
    assert_eq!(draft.validate(), Ok(()));
    assert!(draft.recipients[0].updaters().is_empty());
    assert_eq!(draft.recipients[1].updaters(), &[reviewer]);
    let Measurement::Numeric { target, .. } = draft.measurement_for(&draft.recipients[0]) else {
        panic!("expected a number");
    };
    assert_eq!(target, Decimal::new(8050, 2));
    draft.recipients[0].target_override = Some(Decimal::ZERO);
    assert_eq!(
        draft.validate(),
        Err(BulkGoalIssue::InvalidTarget(assignee))
    );
    draft.recipients[0].target_override = None;
    draft.recipients[0].updater_ids = Some(vec![reviewer, reviewer]);
    assert_eq!(
        draft.validate(),
        Err(BulkGoalIssue::DuplicateUpdater(assignee))
    );
    draft.recipients[0].updater_ids = None;
    draft.recipients[1].employee_id = assignee;
    assert_eq!(
        draft.validate(),
        Err(BulkGoalIssue::DuplicateRecipient(assignee))
    );
}

async fn member(pool: &PgPool, company: Uuid, employee: Option<Uuid>, role: &str) -> Uuid {
    let user = Uuid::new_v4();
    let membership = Uuid::new_v4();
    sqlx::query("INSERT INTO users(id,issuer,subject) VALUES($1,'goal-bulk-test',$2)")
        .bind(user)
        .bind(user.to_string())
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO company_memberships(id,company_id,user_id,employee_id) VALUES($1,$2,$3,$4)",
    )
    .bind(membership)
    .bind(company)
    .bind(user)
    .bind(employee)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,$4)")
        .bind(Uuid::new_v4())
        .bind(company)
        .bind(membership)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    user
}

#[sqlx::test(migrations = "./migrations")]
async fn bulk_drafts_preserve_scope_roster_and_atomic_revisions(pool: PgPool) {
    let company = Uuid::new_v4();
    let foreign = Uuid::new_v4();
    let assignee = Uuid::from_u128(1);
    let reviewer = Uuid::from_u128(2);
    let foreign_employee = Uuid::from_u128(3);
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a'),($2,'B','B','b')")
        .bind(company).bind(foreign).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO employees(id,company_id,company_employee_id,name)
                 VALUES($1,$4,'001','A'),($2,$4,'002','B'),($3,$5,'001','Outside')",
    )
    .bind(assignee)
    .bind(reviewer)
    .bind(foreign_employee)
    .bind(company)
    .bind(foreign)
    .execute(&pool)
    .await
    .unwrap();
    let access = PostgresAccess::new(pool.clone());
    let admin_id = member(&pool, company, None, "company_admin").await;
    let reviewer_id = member(&pool, company, Some(reviewer), "employee").await;
    let foreign_id = member(&pool, foreign, Some(foreign_employee), "company_admin").await;
    let admin = require_company(&access, admin_id, company)
        .await
        .unwrap()
        .unwrap();
    let employee = require_company(&access, reviewer_id, company)
        .await
        .unwrap()
        .unwrap();
    let outsider = require_company(&access, foreign_id, foreign)
        .await
        .unwrap()
        .unwrap();
    let repo = PostgresGoalAssignments::new(pool.clone());
    let version = save_draft(&repo, &admin, None, draft(assignee, reviewer))
        .await
        .unwrap();
    let saved = read_draft(&repo, &admin, version.id).await.unwrap();
    assert_eq!(saved.version.revision, 1);
    assert!(!saved.submitted);
    assert_eq!(saved.draft.title, "Resolve tickets");
    assert_eq!(
        saved.draft.recipients[0].target_override,
        Some(Decimal::new(8050, 2))
    );
    assert!(saved.draft.recipients[0].updaters().is_empty());
    assert_eq!(saved.draft.recipients[1].updaters(), &[reviewer]);
    assert!(matches!(
        read_draft(&repo, &employee, version.id).await,
        Err(BulkGoalError::Forbidden)
    ));
    assert!(matches!(
        read_draft(&repo, &outsider, version.id).await,
        Err(BulkGoalError::NotFound)
    ));

    let mut invalid = draft(assignee, reviewer);
    invalid.recipients[0].updater_ids = Some(vec![foreign_employee]);
    assert!(matches!(
        save_draft(&repo, &admin, Some(version), invalid).await,
        Err(BulkGoalError::InvalidEmployee)
    ));
    let mut invalid = draft(assignee, reviewer);
    invalid.reviewer_id = Some(foreign_employee);
    assert!(matches!(
        save_draft(&repo, &admin, Some(version), invalid).await,
        Err(BulkGoalError::InvalidReviewer)
    ));
    let unchanged = read_draft(&repo, &admin, version.id).await.unwrap();
    assert_eq!(unchanged.version.revision, 1);
    assert_eq!(unchanged.draft, saved.draft);

    let replacement = || {
        let mut draft = draft(assignee, reviewer);
        draft.recipients.pop();
        draft
    };
    let (a, b) = tokio::join!(
        save_draft(&repo, &admin, Some(version), replacement()),
        save_draft(&repo, &admin, Some(version), replacement()),
    );
    assert!(matches!(
        (a, b),
        (Ok(_), Err(BulkGoalError::Conflict)) | (Err(BulkGoalError::Conflict), Ok(_))
    ));
    let edited = read_draft(&repo, &admin, version.id).await.unwrap();
    assert_eq!(edited.version.revision, 2);
    assert_eq!(edited.draft.recipients.len(), 1);

    use employee_performance::application::goal_assignments::list_batches;
    sqlx::query("INSERT INTO goal_assignment_batches(company_id,id,title,description,starts_on,ends_on,measurement,submitted_at)
                 SELECT b.company_id,gen_random_uuid(),'Earlier batch','',b.starts_on-1,b.ends_on-1,b.measurement,now()
                 FROM goal_assignment_batches b CROSS JOIN generate_series(1,50)
                 WHERE b.company_id=$1 AND b.id=$2")
        .bind(company).bind(version.id).execute(&pool).await.unwrap();
    let first = list_batches(&repo, &admin, 0).await.unwrap();
    assert!(first.has_more);
    assert_eq!(first.items.len(), 50);
    assert_eq!(first.items[0].version.id, version.id);
    assert_eq!(first.items[0].version.revision, 2);
    assert_eq!(first.items[0].recipient_count, 1);
    assert!(!first.items[0].submitted);
    let last = list_batches(&repo, &admin, 50).await.unwrap();
    assert!(!last.has_more);
    assert_eq!(last.items.len(), 1);
    assert!(last.items[0].submitted);
    assert!(
        !first
            .items
            .iter()
            .any(|row| row.version.id == last.items[0].version.id)
    );
    assert!(
        list_batches(&repo, &outsider, 0)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert!(matches!(
        list_batches(&repo, &employee, 0).await,
        Err(BulkGoalError::Forbidden)
    ));

    assert!(edited.draft.recipients[0].updaters().is_empty());

    use employee_performance::{
        application::{
            approvals::Decision,
            goal_assignments::{
                BranchDecision, BranchRequest, BranchStatus, BulkGoalDecisionRepository,
                read_outcomes, submit_draft,
            },
            goals::{GoalReadRepository, GoalWriteError, RecordProgress, record_approved_progress},
        },
        domain::goals::MeasureValue,
        infrastructure::PostgresGoals,
    };
    let immediate = Uuid::from_u128(11);
    let pending = Uuid::from_u128(12);
    sqlx::query(
        "INSERT INTO branches(id,company_id,name) VALUES($1,$3,'Immediate'),($2,$3,'Pending')",
    )
    .bind(immediate)
    .bind(pending)
    .bind(company)
    .execute(&pool)
    .await
    .unwrap();
    for (employee, branch) in [(assignee, immediate), (reviewer, pending)] {
        sqlx::query("INSERT INTO work_assignments(id,company_id,employee_id,branch_id,starts_on) VALUES($1,$2,$3,$4,'2000-01-01')")
            .bind(Uuid::new_v4()).bind(company).bind(employee).bind(branch).execute(&pool).await.unwrap();
    }
    let policy = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO approval_policies(id,company_id,branch_id,workflow,enabled)
                 VALUES($1,$3,NULL,'kpi_creation',true),($2,$3,$4,'kpi_creation',false)",
    )
    .bind(policy)
    .bind(Uuid::new_v4())
    .bind(company)
    .bind(immediate)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind) VALUES($1,$2,0,0,'manager')")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    let today: NaiveDate = sqlx::query_scalar(
        "SELECT (now() AT TIME ZONE time_zone)::date FROM companies WHERE id=$1",
    )
    .bind(company)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut input = draft(assignee, reviewer);
    input.period = GoalPeriod {
        start: today,
        end: today.succ_opt().unwrap(),
    };
    let cycle = Uuid::new_v4();
    sqlx::query("INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on) VALUES($1,$2,'Bulk cycle',$3,$4)")
        .bind(cycle).bind(company).bind(input.period.start).bind(input.period.end).execute(&pool).await.unwrap();
    input.cycle_id = Some(Uuid::new_v4());
    assert!(matches!(
        save_draft(&repo, &admin, None, {
            let mut invalid = draft(assignee, reviewer);
            invalid.period = input.period;
            invalid.cycle_id = input.cycle_id;
            invalid
        })
        .await,
        Err(BulkGoalError::InvalidCycle)
    ));
    let parent = Uuid::new_v4();
    let key_result = Uuid::new_v4();
    let mut parent_tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO goals(id,company_id,owner_id,creator_membership_id,title,goal_type,starts_on,ends_on,approved_version)
                 VALUES($1,$2,$3,$4,'Team outcome','team',$5,$6,1)")
        .bind(parent).bind(company).bind(assignee).bind(admin.membership_id).bind(input.period.start).bind(input.period.end)
        .execute(&mut *parent_tx).await.unwrap();
    sqlx::query(
        "INSERT INTO goal_key_results(id,company_id,goal_id,title) VALUES($1,$2,$3,'Team result')",
    )
    .bind(key_result)
    .bind(company)
    .bind(parent)
    .execute(&mut *parent_tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition)
                 VALUES($1,$2,1,$3,'{}'::jsonb)",
    )
    .bind(company)
    .bind(parent)
    .bind(admin.membership_id)
    .execute(&mut *parent_tx)
    .await
    .unwrap();
    parent_tx.commit().await.unwrap();
    input.alignment = Some(employee_performance::application::goals::Alignment {
        parent_goal_id: parent,
        parent_result_id: Some(key_result),
    });
    input.cycle_id = Some(cycle);
    let batch = save_draft(&repo, &admin, None, input).await.unwrap();
    assert!(matches!(
        submit_draft(&repo,&admin,batch).await,
        Err(BulkGoalError::InvalidApprovalRoute {branch, stage:Some(0),selector:Some(0)}) if branch==pending
    ));
    assert!(!read_draft(&repo, &admin, batch.id).await.unwrap().submitted);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM goals WHERE goal_type='individual'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    sqlx::query("UPDATE approval_policy_selectors SET kind='employee',employee_id=$3 WHERE company_id=$1 AND policy_id=$2")
        .bind(company).bind(policy).bind(reviewer).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,1,false)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id)
                 VALUES($1,$2,1,0,'employee',$3)",
    )
    .bind(company)
    .bind(policy)
    .bind(reviewer)
    .execute(&pool)
    .await
    .unwrap();
    let (first, retry) = tokio::join!(
        submit_draft(&repo, &admin, batch),
        submit_draft(&repo, &admin, batch)
    );
    let outcomes = match (first, retry) {
        (Ok(rows), Err(BulkGoalError::Conflict)) | (Err(BulkGoalError::Conflict), Ok(rows)) => rows,
        result => panic!("expected one successful submission, got {result:?}"),
    };
    assert_eq!(outcomes.len(), 2);
    assert_eq!(outcomes[0].branch_id, immediate);
    assert!(!outcomes[0].requires_approval);
    assert_eq!(outcomes[0].goal_ids.len(), 1);
    assert_eq!(outcomes[1].branch_id, pending);
    assert!(outcomes[1].requires_approval);
    assert!(outcomes[1].goal_ids.is_empty());
    use employee_performance::application::goal_assignments::{
        BulkApprovalRequest, BulkGoalBranchApprovalReader, BulkGoalInboxRepository,
    };
    let inbox = repo.approval_inbox(&employee, 0).await.unwrap();
    assert_eq!(inbox.len(), 1);
    assert_eq!(inbox[0].stages, [0]);
    assert!(
        matches!(&inbox[0].request, BulkApprovalRequest::Branch(request)
        if request.batch_id == batch.id && request.branch_id == pending)
    );
    assert!(repo.approval_inbox(&admin, 0).await.unwrap().is_empty());
    let pending_request = BranchRequest {
        batch_id: batch.id,
        branch_id: pending,
    };
    let detail = repo
        .branch_approval(&employee, pending_request)
        .await
        .unwrap();
    assert_eq!(detail.recipients.len(), 1);
    assert_eq!(detail.recipients[0].employee_id, reviewer);
    assert!(matches!(
        repo.branch_approval(&admin, pending_request).await,
        Err(BulkGoalError::NotFound)
    ));
    let saved_outcomes = read_outcomes(&repo, &admin, batch.id).await.unwrap();
    assert_eq!(saved_outcomes.len(), 2);
    assert!(saved_outcomes.iter().any(|row| row.branch_id == immediate
        && row.goal_id == Some(outcomes[0].goal_ids[0])
        && matches!(row.status, BranchStatus::Active)));
    assert!(saved_outcomes.iter().any(|row| row.branch_id == pending
        && row.goal_id.is_none()
        && matches!(row.status, BranchStatus::Pending)));
    assert!(matches!(
        read_outcomes(&repo, &employee, batch.id).await,
        Err(BulkGoalError::Forbidden)
    ));
    let goal = outcomes[0].goal_ids[0];
    let goals = PostgresGoals::new(pool.clone());
    let responsibilities = goals
        .list(
            &employee,
            employee_performance::application::goals::GoalListFilter {
                responsibilities: true,
                mine: false,
                needs_update: false,
                needs_closeout: false,
                goal_type: None,
                cycle_id: None,
                parent_goal_id: None,
                search: String::new(),
                offset: 0,
            },
        )
        .await
        .unwrap();
    let review_row = responsibilities
        .items
        .iter()
        .find(|row| row.id == goal)
        .unwrap();
    assert!(!review_row.can_update);
    let as_reviewer = goals.detail(&employee, goal).await.unwrap();
    assert_eq!(as_reviewer.definition.owner_id, assignee);
    assert_eq!(as_reviewer.definition.cycle_id, Some(cycle));
    assert_eq!(
        as_reviewer.definition.alignment.unwrap().parent_result_id,
        Some(key_result)
    );
    assert!(!as_reviewer.can_edit);
    assert!(
        matches!(as_reviewer.results[0].measurement, Some(Measurement::Numeric { target,.. }) if target == Decimal::new(8050,2))
    );
    let owner_id = member(&pool, company, Some(assignee), "employee").await;
    let owner = require_company(&access, owner_id, company)
        .await
        .unwrap()
        .unwrap();
    assert!(
        goals
            .editable_measurements(&owner, Some(goal))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        record_approved_progress(
            &goals,
            &owner,
            RecordProgress {
                effective_date: Some(today),
                update_method: ProgressUpdateMethod::AddChange,
                goal_id: goal,
                key_result_id: as_reviewer.results[0].id,
                expected_revision: 1,
                value: MeasureValue::Decimal(Decimal::ONE),
                note: String::new(),
            }
        )
        .await,
        Err(GoalWriteError::Forbidden)
    ));
    let request = BranchRequest {
        batch_id: batch.id,
        branch_id: pending,
    };
    assert!(matches!(
        repo.decide(&owner, request, None, Decision::Approve).await,
        Err(BulkGoalError::NotFound)
    ));
    assert!(matches!(
        repo.decide(&employee, request, Some(1), Decision::Approve)
            .await,
        Err(BulkGoalError::Forbidden)
    ));
    assert_eq!(
        repo.decide(&employee, request, None, Decision::Approve)
            .await
            .unwrap(),
        BranchDecision::Pending
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM goals WHERE goal_type='individual'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        1
    );
    // Transfers and policy edits happen after the approvers and branch were snapshotted.
    sqlx::query("UPDATE work_assignments SET branch_id=$3 WHERE company_id=$1 AND employee_id=$2")
        .bind(company)
        .bind(reviewer)
        .bind(immediate)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE approval_policies SET enabled=false WHERE company_id=$1 AND id=$2")
        .bind(company)
        .bind(policy)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE goal_cycles SET archived=true WHERE company_id=$1 AND id=$2")
        .bind(company)
        .bind(cycle)
        .execute(&pool)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        repo.decide(&employee, request, None, Decision::Approve),
        repo.decide(&employee, request, None, Decision::Approve),
    );
    let approved = match (a, b) {
        (Ok(BranchDecision::Active(ids)), Err(BulkGoalError::Conflict))
        | (Err(BulkGoalError::Conflict), Ok(BranchDecision::Active(ids))) => ids,
        result => panic!("expected one final decision, got {result:?}"),
    };
    assert!(
        read_outcomes(&repo, &admin, batch.id)
            .await
            .unwrap()
            .iter()
            .any(|row| row.branch_id == pending
                && row.goal_id == approved.first().copied()
                && matches!(row.status, BranchStatus::Active))
    );
    assert!(matches!(
        repo.branch_approval(&employee, pending_request).await,
        Err(BulkGoalError::NotFound)
    ));
    assert_eq!(approved.len(), 1);
    assert_eq!(
        goals
            .detail(&employee, approved[0])
            .await
            .unwrap()
            .definition
            .alignment
            .unwrap()
            .parent_goal_id,
        parent
    );

    assert_eq!(
        goals
            .detail(&employee, approved[0])
            .await
            .unwrap()
            .definition
            .cycle_id,
        Some(cycle)
    );

    assert_eq!(
        goals
            .detail(&employee, approved[0])
            .await
            .unwrap()
            .definition
            .owner_id,
        reviewer
    );
    let persisted: (Uuid, Uuid) = sqlx::query_as(
        "SELECT branch_id,goal_id FROM goal_assignment_recipients WHERE company_id=$1 AND batch_id=$2 AND employee_id=$3"
    ).bind(company).bind(batch.id).bind(reviewer).fetch_one(&pool).await.unwrap();
    assert_eq!(persisted, (pending, approved[0]));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM goals WHERE goal_type='individual'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        2
    );

    sqlx::query("UPDATE work_assignments SET branch_id=$3 WHERE company_id=$1 AND employee_id=$2")
        .bind(company)
        .bind(reviewer)
        .bind(pending)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE approval_policies SET enabled=true,parallel=true WHERE company_id=$1 AND id=$2",
    )
    .bind(company)
    .bind(policy)
    .execute(&pool)
    .await
    .unwrap();
    let mut fresh = draft(assignee, reviewer);
    fresh.period = GoalPeriod {
        start: today,
        end: today,
    };
    let second_batch = save_draft(&repo, &admin, None, fresh).await.unwrap();
    submit_draft(&repo, &admin, second_batch).await.unwrap();
    let second_request = BranchRequest {
        batch_id: second_batch.id,
        branch_id: pending,
    };
    assert!(matches!(
        repo.decide(&employee, second_request, None, Decision::Reject)
            .await,
        Err(BulkGoalError::StageRequired)
    ));
    assert_eq!(
        repo.decide(&employee, second_request, Some(1), Decision::Approve)
            .await
            .unwrap(),
        BranchDecision::Pending
    );
    assert_eq!(
        repo.decide(&employee, second_request, Some(0), Decision::Reject)
            .await
            .unwrap(),
        BranchDecision::Rejected
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM goals WHERE goal_type='individual'")
            .fetch_one(&pool)
            .await
            .unwrap(),
        3
    );
    use employee_performance::{
        application::goal_assignments::{
            BulkGoalTargetRepository, TargetChange, TargetDecision, TargetSubmission,
            propose_target,
        },
        infrastructure::goal_assignment_targets::PostgresGoalAssignmentTargets,
    };
    let targets = PostgresGoalAssignmentTargets::new(pool.clone());
    let goal_id = approved[0];
    let before = goals.detail(&employee, goal_id).await.unwrap();
    let result = before.results[0].id;
    record_approved_progress(
        &goals,
        &employee,
        RecordProgress {
            effective_date: Some(today),
            update_method: ProgressUpdateMethod::AddChange,
            goal_id,
            key_result_id: result,
            expected_revision: 0,
            value: MeasureValue::Decimal(Decimal::from(50)),
            note: String::new(),
        },
    )
    .await
    .unwrap();
    sqlx::query("UPDATE work_assignments SET branch_id=$3 WHERE company_id=$1 AND employee_id=$2")
        .bind(company)
        .bind(reviewer)
        .bind(immediate)
        .execute(&pool)
        .await
        .unwrap();
    let target_policy = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO approval_policies(id,company_id,branch_id,workflow,enabled)
                 VALUES($1,$2,$3,'kpi_target_change',true)",
    )
    .bind(target_policy)
    .bind(company)
    .bind(pending)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(target_policy).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id)
                 VALUES($1,$2,0,0,'employee',$3)",
    )
    .bind(company)
    .bind(target_policy)
    .bind(reviewer)
    .execute(&pool)
    .await
    .unwrap();
    let change = TargetChange {
        batch_id: batch.id,
        employee_id: reviewer,
        expected_version: 1,
        target_override: Some(Decimal::from(200)),
    };
    let (a, b) = tokio::join!(
        propose_target(&targets, &admin, change),
        propose_target(&targets, &admin, change)
    );
    let revision = match (a, b) {
        (Ok(TargetSubmission::Pending(id)), Err(BulkGoalError::Conflict))
        | (Err(BulkGoalError::Conflict), Ok(TargetSubmission::Pending(id))) => id,
        outcome => panic!("expected one pending revision, got {outcome:?}"),
    };
    let inbox = repo.approval_inbox(&employee, 0).await.unwrap();
    assert!(inbox.iter().any(|item| matches!(&item.request,
        BulkApprovalRequest::Target { revision_id, employee_id, proposed, .. }
        if *revision_id == revision && *employee_id == reviewer && *proposed == Decimal::from(200))));
    use employee_performance::application::goal_assignments::assign_bulk_cycle;
    assert!(matches!(
        assign_bulk_cycle(&repo, &admin, batch.id, reviewer, cycle).await,
        Err(BulkGoalError::Conflict)
    ));
    let outcomes = read_outcomes(&repo, &admin, batch.id).await.unwrap();
    let pending = outcomes
        .iter()
        .find(|row| row.employee_id == reviewer)
        .unwrap();
    assert_eq!(pending.goal_version, Some(1));
    assert_eq!(pending.effective_target, Decimal::new(10050, 2));
    assert_eq!(pending.pending_target_revision_id, Some(revision));
    assert_eq!(goals.detail(&employee, goal_id).await.unwrap().version, 1);
    let (a, b) = tokio::join!(
        targets.decide_target(&employee, revision, None, Decision::Approve),
        targets.decide_target(&employee, revision, None, Decision::Approve),
    );
    assert!(matches!(
        (a, b),
        (Ok(TargetDecision::Applied), Err(BulkGoalError::Conflict))
            | (Err(BulkGoalError::Conflict), Ok(TargetDecision::Applied))
    ));
    assert!(!repo.approval_inbox(&employee, 0).await.unwrap().iter().any(|item|
        matches!(&item.request, BulkApprovalRequest::Target { revision_id, .. } if *revision_id == revision)));
    let updated = goals.detail(&employee, goal_id).await.unwrap();
    assert_eq!(updated.version, 2);
    let outcomes = read_outcomes(&repo, &admin, batch.id).await.unwrap();
    let applied = outcomes
        .iter()
        .find(|row| row.employee_id == reviewer)
        .unwrap();
    assert_eq!(applied.goal_version, Some(2));
    assert_eq!(applied.effective_target, Decimal::from(200));
    assert_eq!(applied.pending_target_revision_id, None);
    assert_eq!(updated.progress, Some(Decimal::from(25)));
    assert_eq!(updated.history.len(), 1);
    let reset = TargetChange {
        expected_version: 2,
        target_override: None,
        ..change
    };
    let TargetSubmission::Pending(id) = propose_target(&targets, &admin, reset).await.unwrap()
    else {
        panic!("expected reset approval");
    };
    assert_eq!(
        targets
            .decide_target(&employee, id, None, Decision::Reject)
            .await
            .unwrap(),
        TargetDecision::Rejected
    );
    assert_eq!(goals.detail(&employee, goal_id).await.unwrap().version, 2);
    assert!(matches!(
        propose_target(&targets, &admin, change).await,
        Err(BulkGoalError::Conflict)
    ));
    let immediate_reset = TargetChange {
        batch_id: batch.id,
        employee_id: assignee,
        expected_version: 1,
        target_override: None,
    };
    assert!(matches!(
        propose_target(&targets, &admin, immediate_reset)
            .await
            .unwrap(),
        TargetSubmission::Applied(_)
    ));
    let reset_goal = goals.detail(&owner, goal).await.unwrap();
    assert!(
        matches!(reset_goal.definition.measurement,Some(Measurement::Numeric{target,..}) if target==Decimal::new(10050,2))
    );
    let assigned_cycle = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on)
                 SELECT $1,company_id,'Assigned later',starts_on,ends_on FROM goals WHERE id=$2",
    )
    .bind(assigned_cycle)
    .bind(goal_id)
    .execute(&pool)
    .await
    .unwrap();
    let before = goals.detail(&employee, goal_id).await.unwrap();
    assert!(matches!(
        assign_bulk_cycle(&repo, &employee, batch.id, reviewer, assigned_cycle).await,
        Err(BulkGoalError::Forbidden)
    ));
    assign_bulk_cycle(&repo, &admin, batch.id, reviewer, assigned_cycle)
        .await
        .unwrap();
    assign_bulk_cycle(&repo, &admin, batch.id, reviewer, assigned_cycle)
        .await
        .unwrap();
    let after = goals.detail(&employee, goal_id).await.unwrap();
    assert_eq!(after.definition.cycle_id, Some(assigned_cycle));
    assert_eq!(after.version, before.version + 1);
    assert_eq!(after.progress, before.progress);
    assert_eq!(after.history.len(), before.history.len());
}

#[sqlx::test(migrations = "./migrations")]
async fn legacy_preview_preserves_states_actuals_and_suggests_overlaps(pool: PgPool) {
    use employee_performance::{
        application::legacy_kpi_migration::{LegacyKpiStatus, preview},
        infrastructure::legacy_kpi_migration::PostgresLegacyKpiMigration,
    };

    let company = Uuid::new_v4();
    let other = Uuid::new_v4();
    let branch = Uuid::new_v4();
    let employee_id = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a'),($2,'B','B','b')")
        .bind(company).bind(other).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO branches(id,company_id,name) VALUES($1,$2,'North')")
        .bind(branch)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$2,'001','Owner')",
    )
    .bind(employee_id)
    .bind(company)
    .execute(&pool)
    .await
    .unwrap();
    let access = PostgresAccess::new(pool.clone());
    let admin_id = member(&pool, company, None, "company_admin").await;
    let employee_user = member(&pool, company, Some(employee_id), "employee").await;
    let foreign_id = member(&pool, other, None, "company_admin").await;
    let admin = require_company(&access, admin_id, company)
        .await
        .unwrap()
        .unwrap();
    let employee = require_company(&access, employee_user, company)
        .await
        .unwrap()
        .unwrap();
    let foreign = require_company(&access, foreign_id, other)
        .await
        .unwrap()
        .unwrap();

    for (id, name, mode) in [
        (Uuid::from_u128(1), "Resolution rate", "latest_value"),
        (Uuid::from_u128(2), "Ticket count", "accumulate"),
        (Uuid::from_u128(3), "Waiting", "latest_value"),
        (Uuid::from_u128(4), "Rejected", "latest_value"),
        (Uuid::from_u128(5), "Unassigned draft", "latest_value"),
    ] {
        sqlx::query("INSERT INTO kpis(company_id,id,name,description,unit,default_target,starts_on,ends_on,progress_mode)
                     VALUES($1,$2,$3,'','tickets',100.50,'2026-01-01','2026-01-31',$4)")
            .bind(company).bind(id).bind(name).bind(mode).execute(&pool).await.unwrap();
    }
    for (index, state) in [
        (1, "active"),
        (2, "active"),
        (3, "pending"),
        (4, "rejected"),
    ] {
        let id = Uuid::from_u128(index);
        sqlx::query("UPDATE kpis SET submitted_at=now() WHERE company_id=$1 AND id=$2")
            .bind(company)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO kpi_branch_requests(company_id,kpi_id,branch_id,submitted_by,status,parallel)
                     VALUES($1,$2,$3,$4,$5,false)")
            .bind(company).bind(id).bind(branch).bind(admin.membership_id).bind(state).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO kpi_assignments(company_id,kpi_id,employee_id,branch_id,submitted_target,target_override)
                     VALUES($1,$2,$3,$4,100.50,80.25)")
            .bind(company).bind(id).bind(employee_id).bind(branch).execute(&pool).await.unwrap();
    }
    for (index, value, day) in [
        (1, 12, 20),
        (1, 8, 15),
        (2, 12, 20),
        (2, 8, 15),
        (2, -2, 21),
    ] {
        sqlx::query("INSERT INTO kpi_check_ins(company_id,kpi_id,employee_id,author_id,actual,effective_on,target_revision,target)
                     VALUES($1,$2,$3,$3,$4,make_date(2026,1,$5),1,80.25)")
            .bind(company).bind(Uuid::from_u128(index)).bind(employee_id).bind(value).bind(day)
            .execute(&pool).await.unwrap();
    }
    let pending_target = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO kpi_target_revisions(company_id,id,kpi_id,employee_id,branch_id,submitted_by,
                 expected_revision,previous_target,proposed_target,proposed_override,status,parallel)
                 VALUES($1,$2,$3,$4,$5,$6,1,80.25,90,90,'pending',false)",
    )
    .bind(company)
    .bind(pending_target)
    .bind(Uuid::from_u128(2))
    .bind(employee_id)
    .bind(branch)
    .bind(admin.membership_id)
    .execute(&pool)
    .await
    .unwrap();

    let goal = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO goals(id,company_id,owner_id,creator_membership_id,goal_type,title,starts_on,ends_on,approved_version)
                 VALUES($1,$2,$3,$4,'individual','Resolution rate','2026-01-10','2026-02-01',1)")
        .bind(goal).bind(company).bind(employee_id).bind(admin.membership_id).execute(&mut *tx).await.unwrap();
    sqlx::query(
        "INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition)
                 VALUES($1,$2,1,$3,'{}'::jsonb)",
    )
    .bind(company)
    .bind(goal)
    .bind(admin.membership_id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let repo = PostgresLegacyKpiMigration::new(pool.clone());
    let page = preview(&repo, &admin, 0).await.unwrap();
    assert!(!page.has_more);
    assert_eq!(page.items.len(), 5);
    let row = |id| {
        page.items
            .iter()
            .find(|row| row.kpi_id == Uuid::from_u128(id))
            .unwrap()
    };
    assert_eq!(row(1).status, LegacyKpiStatus::Cleared);
    assert_eq!(row(1).target, Decimal::new(8025, 2));
    assert_eq!(row(1).actual, Some(Decimal::from(12)));
    assert_eq!(row(1).check_in_count, 2);
    assert_eq!(row(1).overlaps[0].goal_id, goal);
    assert_eq!(row(2).actual, Some(Decimal::from(18)));
    assert_eq!(row(2).pending_target_revision_id, Some(pending_target));
    assert_eq!(row(3).status, LegacyKpiStatus::PendingApproval);
    assert_eq!(row(4).status, LegacyKpiStatus::Rejected);
    assert_eq!(row(5).status, LegacyKpiStatus::Draft);
    assert_eq!(row(5).employee_id, None);
    assert_eq!(row(5).actual, None);
    assert!(matches!(
        preview(&repo, &employee, 0).await,
        Err(BulkGoalError::Forbidden)
    ));
    assert!(preview(&repo, &foreign, 0).await.unwrap().items.is_empty());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legacy_kpi_goal_links")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    use employee_performance::{
        application::{
            goals::GoalReadRepository,
            legacy_kpi_migration::{
                ImportClearedKpi, LegacyKpiScoring, configure_imported_scoring, import_cleared,
            },
        },
        infrastructure::PostgresGoals,
    };
    let first = ImportClearedKpi {
        kpi_id: Uuid::from_u128(1),
        employee_id,
        confirm_new_goal: false,
        existing_goal_id: None,
        scoring: None,
    };
    assert!(matches!(
        import_cleared(&repo, &admin, first).await,
        Err(BulkGoalError::LegacyOverlap)
    ));
    let waiting = ImportClearedKpi {
        kpi_id: Uuid::from_u128(2),
        ..first
    };
    assert!(matches!(
        import_cleared(&repo, &admin, waiting).await,
        Err(BulkGoalError::LegacyMigrationBlocked)
    ));
    assert!(matches!(
        import_cleared(
            &repo,
            &admin,
            ImportClearedKpi {
                kpi_id: Uuid::from_u128(3),
                ..first
            }
        )
        .await,
        Err(BulkGoalError::LegacyMigrationBlocked)
    ));
    assert!(matches!(
        import_cleared(&repo, &foreign, first).await,
        Err(BulkGoalError::NotFound)
    ));
    sqlx::query("UPDATE kpi_check_ins SET evidence_url='https://example.org/evidence' WHERE company_id=$1 AND kpi_id=$2")
        .bind(company).bind(first.kpi_id).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO kpi_progress_updaters(company_id,kpi_id,employee_id,updater_id) VALUES($1,$2,$3,$3)")
        .bind(company).bind(first.kpi_id).bind(employee_id).execute(&pool).await.unwrap();
    let delegate_id = Uuid::new_v4();
    sqlx::query("INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$2,'002','Delegate')")
        .bind(delegate_id).bind(company).execute(&pool).await.unwrap();
    let delegate_user = member(&pool, company, Some(delegate_id), "employee").await;
    let delegate = require_company(&access, delegate_user, company)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("INSERT INTO kpi_progress_updaters(company_id,kpi_id,employee_id,updater_id) VALUES($1,$2,$3,$4)")
        .bind(company).bind(first.kpi_id).bind(employee_id).bind(delegate_id).execute(&pool).await.unwrap();
    let mut updaters = vec![employee_id, delegate_id];
    updaters.sort_unstable();
    let first = ImportClearedKpi {
        confirm_new_goal: true,
        ..first
    };
    let (a, b) = tokio::join!(
        import_cleared(&repo, &admin, first),
        import_cleared(&repo, &admin, first)
    );
    let migrated = a.unwrap();
    assert_eq!(b.unwrap(), migrated);
    assert_eq!(migrated.actual, Some(Decimal::from(12)));
    assert_eq!(migrated.target, Decimal::new(8025, 2));
    assert_eq!(migrated.check_in_count, 2);
    let details = PostgresGoals::new(pool.clone())
        .detail(&employee, migrated.goal_id)
        .await
        .unwrap();
    assert!(details.progress.is_none());
    assert_eq!(
        details.legacy_measurement.unwrap().actual,
        Some(Decimal::from(12))
    );
    assert_eq!(details.history.len(), 2);
    assert_eq!(details.results[0].updater_employee_ids, updaters);
    let provenance: (Uuid,String,Decimal)=sqlx::query_as(
        "SELECT u.legacy_author_employee_id,c.evidence_url,c.target FROM legacy_kpi_check_in_links l
         JOIN goal_progress_updates u ON (u.company_id,u.goal_id,u.key_result_id,u.revision)=(l.company_id,l.goal_id,l.key_result_id,l.revision)
         JOIN kpi_check_ins c ON c.id=l.source_check_in_id WHERE l.goal_id=$1 LIMIT 1"
    ).bind(migrated.goal_id).fetch_one(&pool).await.unwrap();
    assert_eq!(
        provenance,
        (
            employee_id,
            "https://example.org/evidence".into(),
            Decimal::new(8025, 2)
        )
    );
    use employee_performance::{
        application::{
            approvals::Decision,
            kpis::{KpiTargetApprovalRepository, TargetDecision},
        },
        infrastructure::kpi_targets::PostgresKpiTargets,
    };
    sqlx::query("INSERT INTO kpi_target_revision_stages(company_id,revision_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(pending_target).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO kpi_target_revision_approvers(company_id,revision_id,stage,employee_id) VALUES($1,$2,0,$3)")
        .bind(company).bind(pending_target).bind(employee_id).execute(&pool).await.unwrap();
    assert_eq!(
        PostgresKpiTargets::new(pool.clone())
            .decide_target(&employee, pending_target, Some(0), Decision::Approve)
            .await
            .unwrap(),
        TargetDecision::Applied
    );
    use employee_performance::{
        application::kpis::{BranchDecision, BranchRequestKey, KpiBranchApprovalRepository},
        infrastructure::kpi_approvals::PostgresKpiApprovals,
    };
    let pending_kpi = Uuid::from_u128(3);
    sqlx::query("INSERT INTO kpi_branch_stages(company_id,kpi_id,branch_id,stage,all_required) VALUES($1,$2,$3,0,true)")
        .bind(company).bind(pending_kpi).bind(branch).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO kpi_branch_approvers(company_id,kpi_id,branch_id,stage,employee_id) VALUES($1,$2,$3,0,$4)")
        .bind(company).bind(pending_kpi).bind(branch).bind(employee_id).execute(&pool).await.unwrap();
    assert_eq!(
        PostgresKpiApprovals::new(pool.clone())
            .decide_branch(
                &employee,
                BranchRequestKey {
                    kpi_id: pending_kpi,
                    branch_id: branch
                },
                Some(0),
                Decision::Approve
            )
            .await
            .unwrap(),
        BranchDecision::Active
    );
    let cleared = import_cleared(
        &repo,
        &admin,
        ImportClearedKpi {
            kpi_id: pending_kpi,
            ..first
        },
    )
    .await
    .unwrap();
    assert_eq!(cleared.actual, None);
    assert_eq!(cleared.check_in_count, 0);
    let destination = Uuid::new_v4();
    let result = Uuid::new_v4();
    let mut definition = details.definition;
    definition.title = "Existing ticket goal".into();
    definition.results.clear();
    definition.measurement = Some(Measurement::Numeric {
        kind: NumericKind::Number,
        update_method: ProgressUpdateMethod::AddChange,
        direction: Direction::Increase,
        baseline: Decimal::ZERO,
        target: Decimal::from(90),
    });
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO goals(id,company_id,owner_id,creator_membership_id,goal_type,title,starts_on,ends_on,approved_version)
                 VALUES($1,$2,$3,$4,'individual',$5,'2026-01-01','2026-01-31',1)")
        .bind(destination).bind(company).bind(employee_id).bind(admin.membership_id).bind(&definition.title)
        .execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition) VALUES($1,$2,1,$3,$4)")
        .bind(company).bind(destination).bind(admin.membership_id).bind(sqlx::types::Json(&definition))
        .execute(&mut *tx).await.unwrap();
    sqlx::query("INSERT INTO goal_key_results(id,company_id,goal_id,title,measurement,is_goal_measurement,current_value)
                 VALUES($1,$2,$3,$4,$5,true,$6)")
        .bind(result).bind(company).bind(destination).bind(&definition.title).bind(sqlx::types::Json(&definition.measurement))
        .bind(sqlx::types::Json(employee_performance::domain::goals::MeasureValue::Decimal(Decimal::ONE)))
        .execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let link = ImportClearedKpi {
        existing_goal_id: Some(destination),
        ..waiting
    };
    assert!(matches!(
        import_cleared(&repo, &admin, link).await,
        Err(BulkGoalError::LegacyHistoryConflict)
    ));
    assert!(matches!(
        import_cleared(
            &repo,
            &admin,
            ImportClearedKpi {
                existing_goal_id: Some(goal),
                ..waiting
            }
        )
        .await,
        Err(BulkGoalError::LegacyIncompatibleGoal)
    ));
    sqlx::query("UPDATE goal_key_results SET current_value=NULL WHERE id=$1")
        .bind(result)
        .execute(&pool)
        .await
        .unwrap();
    let accumulated = import_cleared(&repo, &admin, link).await.unwrap();
    assert_eq!(accumulated.target, Decimal::from(90));
    assert_eq!(accumulated.actual, Some(Decimal::from(18)));
    assert_eq!(accumulated.goal_id, destination);
    let linked = PostgresGoals::new(pool.clone())
        .detail(&employee, destination)
        .await
        .unwrap();
    assert!(linked.progress.is_some());
    assert_eq!(linked.history.len(), 3);
    assert_eq!(accumulated.check_in_count, 3);
    let scored_kpi = Uuid::from_u128(4);
    sqlx::query("UPDATE kpi_branch_requests SET status='active' WHERE company_id=$1 AND kpi_id=$2")
        .bind(company)
        .bind(scored_kpi)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO kpi_check_ins(company_id,kpi_id,employee_id,author_id,actual,effective_on,target_revision,target)
                 VALUES($1,$2,$3,$3,90.25,'2026-01-20',1,80.25)")
        .bind(company).bind(scored_kpi).bind(employee_id).execute(&pool).await.unwrap();
    let scored_input = ImportClearedKpi {
        kpi_id: scored_kpi,
        scoring: Some(LegacyKpiScoring {
            direction: Direction::Decrease,
            baseline: Decimal::new(10025, 2),
        }),
        ..first
    };
    assert!(matches!(
        import_cleared(
            &repo,
            &admin,
            ImportClearedKpi {
                scoring: Some(LegacyKpiScoring {
                    direction: Direction::Increase,
                    baseline: Decimal::from(100)
                }),
                ..scored_input
            }
        )
        .await,
        Err(BulkGoalError::LegacyInvalidScoring)
    ));
    let scored = import_cleared(&repo, &admin, scored_input).await.unwrap();
    let scored_details = PostgresGoals::new(pool.clone())
        .detail(&employee, scored.goal_id)
        .await
        .unwrap();
    assert_eq!(scored_details.progress, Some(Decimal::from(50)));
    assert!(scored_details.definition.measurement.is_some());
    assert_eq!(scored_details.history.len(), 1);
    assert_eq!(
        import_cleared(&repo, &admin, scored_input).await.unwrap(),
        scored
    );
    use employee_performance::{
        application::goals::{
            GoalListFilter, GoalWriteError, RecordProgress, record_approved_progress,
        },
        domain::goals::MeasureValue,
    };
    sqlx::query("UPDATE goals SET ends_on=current_date+1 WHERE id=$1")
        .bind(migrated.goal_id)
        .execute(&pool)
        .await
        .unwrap();
    let goals = PostgresGoals::new(pool.clone());
    let options = goals
        .editable_measurements(&employee, Some(migrated.goal_id))
        .await
        .unwrap();
    assert_eq!(options.len(), 1);
    assert!(options[0].legacy_measurement.is_some());
    let listing = goals
        .list(
            &delegate,
            GoalListFilter {
                responsibilities: true,
                cycle_id: None,
                needs_closeout: false,
                goal_type: None,
                parent_goal_id: None,
                search: String::new(),
                mine: false,
                needs_update: false,
                offset: 0,
            },
        )
        .await
        .unwrap();
    let listed = listing
        .items
        .iter()
        .find(|item| item.id == migrated.goal_id)
        .unwrap();
    assert!(listed.can_update);
    assert!(!listed.can_edit);
    let update = RecordProgress {
        goal_id: migrated.goal_id,
        key_result_id: options[0].result_id,
        expected_revision: 2,
        value: MeasureValue::Decimal(Decimal::from(16)),
        note: "Recorded in Goals".into(),
        effective_date: None,
        update_method: ProgressUpdateMethod::SetCurrentValue,
    };
    assert!(matches!(
        record_approved_progress(&goals, &admin, update.clone()).await,
        Err(GoalWriteError::Forbidden)
    ));
    assert_eq!(
        record_approved_progress(&goals, &delegate, update)
            .await
            .unwrap(),
        3
    );
    let updated = goals.detail(&employee, migrated.goal_id).await.unwrap();
    assert_eq!(
        updated.legacy_measurement.unwrap().actual,
        Some(Decimal::from(16))
    );
    assert_eq!(updated.progress, None);
    assert_eq!(updated.history.len(), 3);
    let scoring = LegacyKpiScoring {
        direction: Direction::Increase,
        baseline: Decimal::new(-4825, 2),
    };
    assert!(matches!(
        configure_imported_scoring(&repo, &employee, migrated.goal_id, scoring).await,
        Err(BulkGoalError::Forbidden)
    ));
    assert!(matches!(
        configure_imported_scoring(&repo, &foreign, migrated.goal_id, scoring).await,
        Err(BulkGoalError::NotFound)
    ));
    configure_imported_scoring(&repo, &admin, migrated.goal_id, scoring)
        .await
        .unwrap();
    let configured = goals.detail(&employee, migrated.goal_id).await.unwrap();
    assert_eq!(configured.progress, Some(Decimal::from(50)));
    assert_eq!(configured.history.len(), 3);
    assert_eq!(configured.version, updated.version + 1);
    assert_eq!(configured.results[0].id, options[0].result_id);
    assert_eq!(configured.results[0].updater_employee_ids, updaters);
    configure_imported_scoring(&repo, &admin, migrated.goal_id, scoring)
        .await
        .unwrap();
    assert_eq!(
        goals
            .detail(&employee, migrated.goal_id)
            .await
            .unwrap()
            .version,
        configured.version
    );
    assert!(matches!(
        configure_imported_scoring(
            &repo,
            &admin,
            migrated.goal_id,
            LegacyKpiScoring {
                baseline: Decimal::ZERO,
                ..scoring
            }
        )
        .await,
        Err(BulkGoalError::Conflict)
    ));
    use employee_performance::application::legacy_kpi_migration::assign_imported_cycle;
    let cycle = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on)
                 SELECT $1,company_id,'Imported goals',starts_on,ends_on FROM goals WHERE id=$2",
    )
    .bind(cycle)
    .bind(migrated.goal_id)
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        assign_imported_cycle(&repo, &delegate, migrated.goal_id, cycle).await,
        Err(BulkGoalError::Forbidden)
    ));
    assert!(matches!(
        assign_imported_cycle(&repo, &admin, migrated.goal_id, Uuid::new_v4()).await,
        Err(BulkGoalError::LegacyInvalidCycle)
    ));
    assign_imported_cycle(&repo, &admin, migrated.goal_id, cycle)
        .await
        .unwrap();
    assign_imported_cycle(&repo, &admin, migrated.goal_id, cycle)
        .await
        .unwrap();
    let assigned = goals.detail(&employee, migrated.goal_id).await.unwrap();
    assert_eq!(assigned.definition.cycle_id, Some(cycle));
    assert_eq!(assigned.version, configured.version + 1);
    assert_eq!(assigned.progress, configured.progress);
    assert_eq!(assigned.history.len(), configured.history.len());
    let check_ins =
        employee_performance::infrastructure::kpi_check_ins::PostgresKpiCheckIns::new(pool);
    use employee_performance::application::{
        kpi_check_ins::{AssignmentKey, CheckInInput, KpiCheckInRepository, record},
        kpis::KpiError,
    };
    let key = AssignmentKey {
        kpi_id: first.kpi_id,
        employee_id,
    };
    let legacy = check_ins.history(&employee, key, 0).await.unwrap();
    assert_eq!(legacy.linked_goal_id, Some(migrated.goal_id));
    assert!(!legacy.can_submit);
    assert_eq!(legacy.target, Decimal::new(8025, 2));
    assert_eq!(legacy.current_actual, Some(Decimal::from(12)));
    assert_eq!(legacy.entries.len(), 2);
    assert!(
        legacy
            .entries
            .iter()
            .any(|entry| entry.evidence_url.as_deref() == Some("https://example.org/evidence"))
    );
    assert!(matches!(
        record(
            &check_ins,
            &employee,
            key,
            CheckInInput {
                actual: Decimal::ONE,
                effective_on: NaiveDate::from_ymd_opt(2026, 1, 20).unwrap(),
                note: None,
                evidence_url: None,
            }
        )
        .await,
        Err(KpiError::Conflict)
    ));
}
