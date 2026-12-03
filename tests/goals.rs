use chrono::NaiveDate;
use employee_performance::{
    application::{
        access::{CompanyContext, require_company},
        goals::{
            Alignment, GoalDefinition, GoalListFilter, GoalReadRepository, GoalWriteError,
            GoalWriteRepository, KeyResultDefinition, RecordProgress, create_approved_goal,
            record_approved_progress,
        },
    },
    domain::goals::{Direction, GoalPeriod, GoalType, MeasureValue, Measurement, NumericKind},
    infrastructure::{PostgresApprovals, PostgresGoals, access::PostgresAccess},
};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

async fn employee(repo: &PostgresAccess, pool: &PgPool, company: Uuid) -> (Uuid, CompanyContext) {
    let id = Uuid::new_v4();
    let user = Uuid::new_v4();
    let member = Uuid::new_v4();
    sqlx::query("INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$2,$3,'Test employee')")
        .bind(id).bind(company).bind(id.to_string()).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO users(id,issuer,subject) VALUES($1,'test',$2)")
        .bind(user)
        .bind(user.to_string())
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO company_memberships(id,company_id,user_id,employee_id) VALUES($1,$2,$3,$4)",
    )
    .bind(member)
    .bind(company)
    .bind(user)
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,'employee')",
    )
    .bind(Uuid::new_v4())
    .bind(company)
    .bind(member)
    .execute(pool)
    .await
    .unwrap();
    (
        id,
        require_company(repo, user, company).await.unwrap().unwrap(),
    )
}

fn measured(title: &str, updater: Option<Uuid>) -> KeyResultDefinition {
    KeyResultDefinition {
        title: title.into(),
        measurement: Some(Measurement::Numeric {
            update_method: Default::default(),
            kind: NumericKind::Number,
            direction: Direction::Increase,
            baseline: Decimal::ZERO,
            target: Decimal::from(100),
        }),
        updater_employee_id: updater,
        updater_employee_ids: vec![],
    }
}

fn definition(
    owner: Uuid,
    kind: GoalType,
    alignment: Option<Alignment>,
    results: Vec<KeyResultDefinition>,
) -> GoalDefinition {
    GoalDefinition {
        cycle_id: None,
        classification: None,
        updater_employee_ids: vec![],
        measurement: None,
        repeat: None,
        owner_id: owner,
        goal_type: kind,
        title: "Goal".into(),
        description: String::new(),
        alignment,
        results,
        period: GoalPeriod {
            start: NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
            end: NaiveDate::from_ymd_opt(2100, 1, 1).unwrap(),
        },
    }
}

async fn result(pool: &PgPool, goal: Uuid, title: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM goal_key_results WHERE goal_id=$1 AND title=$2")
        .bind(goal)
        .bind(title)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn progress(goal: Uuid, result: Uuid, value: i64, expected_revision: i64) -> RecordProgress {
    RecordProgress {
        effective_date: None,
        update_method: Default::default(),
        goal_id: goal,
        key_result_id: result,
        expected_revision,
        value: MeasureValue::decimal(Decimal::from(value)),
        note: "Check-in".into(),
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn stored_rollups_follow_cross_owner_goals_and_delegate_boundaries(pool: PgPool) {
    let company = Uuid::new_v4();
    let second = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a'),($2,'B','B','b')")
        .bind(company).bind(second).execute(&pool).await.unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (lead, lead_actor) = employee(&repo, &pool, company).await;
    let (owner, owner_actor) = employee(&repo, &pool, company).await;
    let (delegate, delegate_actor) = employee(&repo, &pool, company).await;
    let (foreign, foreign_actor) = employee(&repo, &pool, second).await;

    assert!(matches!(
        create_approved_goal(
            &goals_repo,
            &owner_actor,
            definition(lead, GoalType::Company, None, vec![])
        )
        .await,
        Err(GoalWriteError::Forbidden)
    ));
    let company_goal = create_approved_goal(
        &goals_repo,
        &lead_actor,
        definition(lead, GoalType::Company, None, vec![]),
    )
    .await
    .unwrap();
    let parent = |goal, key| {
        Some(Alignment {
            parent_goal_id: goal,
            parent_result_id: key,
        })
    };
    let team = create_approved_goal(
        &goals_repo,
        &lead_actor,
        definition(
            lead,
            GoalType::Team,
            parent(company_goal, None),
            vec![
                measured("Measured", None),
                KeyResultDefinition {
                    title: "Combined".into(),
                    measurement: None,
                    updater_employee_id: None,
                    updater_employee_ids: vec![],
                },
            ],
        ),
    )
    .await
    .unwrap();
    let combined = result(&pool, team, "Combined").await;
    let team_measure = result(&pool, team, "Measured").await;
    let options = goals_repo.creation_options(&owner_actor).await.unwrap();
    assert_eq!(options.employee_id, Some(owner));
    assert_eq!(
        options
            .employees
            .iter()
            .filter(|e| e.can_be_owner)
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        vec![owner]
    );
    assert!(options.employees.iter().any(|e| e.id == delegate));
    assert!(!options.employees.iter().any(|e| e.id == foreign));
    assert_eq!(
        options
            .parents
            .iter()
            .find(|p| p.id == team)
            .unwrap()
            .results,
        vec![
            (combined, "Combined".into()),
            (team_measure, "Measured".into())
        ]
    );
    assert!(
        goals_repo
            .creation_options(&foreign_actor)
            .await
            .unwrap()
            .parents
            .is_empty()
    );
    record_approved_progress(
        &goals_repo,
        &lead_actor,
        progress(team, team_measure, 80, 0),
    )
    .await
    .unwrap();
    assert!(matches!(
        create_approved_goal(
            &goals_repo,
            &foreign_actor,
            definition(foreign, GoalType::Individual, parent(team, None), vec![])
        )
        .await,
        Err(GoalWriteError::InvalidAlignment)
    ));

    let mut future = definition(
        owner,
        GoalType::Individual,
        parent(team, None),
        vec![measured("Progress", None)],
    );
    future.period.start = NaiveDate::from_ymd_opt(2099, 1, 1).unwrap();
    create_approved_goal(&goals_repo, &owner_actor, future)
        .await
        .unwrap();
    assert_eq!(
        goals_repo
            .summary(&lead_actor, team)
            .await
            .unwrap()
            .contributor_count,
        1
    );
    assert_eq!(
        goals_repo
            .summary(&lead_actor, team)
            .await
            .unwrap()
            .progress,
        Some(80.into())
    );

    for (value, alignment) in [
        (40, parent(team, Some(combined))),
        (60, parent(team, Some(combined))),
        (20, parent(team, None)),
    ] {
        let child = create_approved_goal(
            &goals_repo,
            &owner_actor,
            definition(
                owner,
                GoalType::Individual,
                alignment,
                vec![measured("Progress", Some(delegate))],
            ),
        )
        .await
        .unwrap();
        let key = result(&pool, child, "Progress").await;
        assert!(matches!(
            goals_repo.summary(&delegate_actor, child).await,
            Err(GoalWriteError::NotFound)
        ));
        assert!(matches!(
            record_approved_progress(&goals_repo, &lead_actor, progress(child, key, value, 0))
                .await,
            Err(GoalWriteError::Forbidden)
        ));
        let (a, b) = tokio::join!(
            record_approved_progress(&goals_repo, &delegate_actor, progress(child, key, value, 0)),
            record_approved_progress(&goals_repo, &delegate_actor, progress(child, key, value, 0))
        );
        assert!(matches!(
            (a, b),
            (Ok(1), Err(GoalWriteError::VersionConflict))
                | (Err(GoalWriteError::VersionConflict), Ok(1))
        ));
    }
    let summary = goals_repo.summary(&lead_actor, team).await.unwrap();
    assert_eq!(summary.progress, Some(50.into()));
    assert_eq!(summary.contributor_count, 3);
    assert_eq!(
        goals_repo
            .summary(&lead_actor, company_goal)
            .await
            .unwrap()
            .progress,
        Some(50.into())
    );
    assert!(matches!(
        goals_repo.summary(&foreign_actor, company_goal).await,
        Err(GoalWriteError::NotFound)
    ));
    let updates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM goal_progress_updates WHERE actor_membership_id=$1",
    )
    .bind(delegate_actor.membership_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(updates, 3);
}

#[sqlx::test(migrations = "./migrations")]
async fn goal_creation_waits_for_a_snapshotted_approver(pool: PgPool) {
    use employee_performance::application::approvals::{
        ApprovalRequestReader, Decision, DecisionOutcome, SubmissionOutcome, decide_goal_creation,
        submit_goal_creation,
    };

    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (reviewer, approver) = employee(&repo, &pool, company).await;
    let policy = Uuid::new_v4();
    sqlx::query("INSERT INTO approval_policies(id,company_id,workflow,enabled) VALUES($1,$2,'goal_creation',true)")
        .bind(policy).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id) VALUES($1,$2,0,0,'employee',$3)")
        .bind(company).bind(policy).bind(reviewer).execute(&pool).await.unwrap();

    let SubmissionOutcome::Pending(request) = submit_goal_creation(
        &approvals_repo,
        &actor,
        definition(owner, GoalType::Individual, None, vec![]),
    )
    .await
    .unwrap() else {
        panic!("expected pending request");
    };
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM goals")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    assert!(matches!(
        decide_goal_creation(&approvals_repo, &actor, request, Decision::Approve).await,
        Err(GoalWriteError::Forbidden)
    ));

    let mine = approvals_repo.requests(&actor, false, 0).await.unwrap();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].id, request);
    assert_eq!(mine[0].status, "pending");
    assert!(
        approvals_repo
            .requests(&actor, true, 0)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        approvals_repo
            .requests(&approver, false, 0)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        approvals_repo.requests(&approver, true, 0).await.unwrap()[0].stage,
        Some(0)
    );

    sqlx::query("DELETE FROM approval_policies WHERE id=$1")
        .bind(policy)
        .execute(&pool)
        .await
        .unwrap();
    let (first, second) = tokio::join!(
        decide_goal_creation(&approvals_repo, &approver, request, Decision::Approve),
        decide_goal_creation(&approvals_repo, &approver, request, Decision::Approve),
    );
    let goal = match (first, second) {
        (Ok(DecisionOutcome::Approved(goal)), Err(GoalWriteError::VersionConflict))
        | (Err(GoalWriteError::VersionConflict), Ok(DecisionOutcome::Approved(goal))) => goal,
        decisions => panic!("expected one applied decision, got {decisions:?}"),
    };
    assert_eq!(
        approvals_repo.requests(&actor, false, 0).await.unwrap()[0].status,
        "approved"
    );
    assert!(
        approvals_repo
            .requests(&approver, true, 0)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        goals_repo.summary(&actor, goal).await.unwrap().goal_id,
        goal
    );
    let applied = submit_goal_creation(
        &approvals_repo,
        &actor,
        definition(owner, GoalType::Individual, None, vec![]),
    )
    .await
    .unwrap();
    assert!(matches!(applied, SubmissionOutcome::Applied(id) if id != goal));
}

#[sqlx::test(migrations = "./migrations")]
async fn approval_order_controls_stage_access_and_notification_timing(pool: PgPool) {
    use employee_performance::application::approvals::{
        Decision, DecisionOutcome, SubmissionOutcome, decide_goal_creation_stage,
        submit_goal_creation,
    };

    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (first, first_actor) = employee(&repo, &pool, company).await;
    let (second, second_actor) = employee(&repo, &pool, company).await;
    let policy = Uuid::new_v4();
    sqlx::query("INSERT INTO approval_policies(id,company_id,workflow,enabled) VALUES($1,$2,'goal_creation',true)")
        .bind(policy).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true),($1,$2,1,false)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id)
                 VALUES($1,$2,0,0,'employee',$3),($1,$2,1,0,'employee',$4),($1,$2,1,1,'employee',$3)")
        .bind(company).bind(policy).bind(first).bind(second).execute(&pool).await.unwrap();

    for parallel in [false, true] {
        sqlx::query("UPDATE approval_policies SET parallel=$2 WHERE id=$1")
            .bind(policy)
            .bind(parallel)
            .execute(&pool)
            .await
            .unwrap();
        let SubmissionOutcome::Pending(request) = submit_goal_creation(
            &approvals_repo,
            &actor,
            definition(owner, GoalType::Individual, None, vec![]),
        )
        .await
        .unwrap() else {
            panic!("expected pending request");
        };
        sqlx::query("UPDATE approval_policies SET parallel=$2 WHERE id=$1")
            .bind(policy)
            .bind(!parallel)
            .execute(&pool)
            .await
            .unwrap();
        let count = || async {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM goal_approval_notification_outbox WHERE request_id=$1",
            )
            .bind(request)
            .fetch_one(&pool)
            .await
            .unwrap()
        };
        assert_eq!(count().await, if parallel { 2 } else { 1 });
        let early = decide_goal_creation_stage(
            &approvals_repo,
            &second_actor,
            request,
            1,
            Decision::Approve,
        )
        .await;
        if parallel {
            assert_eq!(early.unwrap(), DecisionOutcome::Pending);
            assert_eq!(count().await, 2);
            assert!(matches!(
                decide_goal_creation_stage(
                    &approvals_repo,
                    &first_actor,
                    request,
                    0,
                    Decision::Approve
                )
                .await
                .unwrap(),
                DecisionOutcome::Approved(_)
            ));
        } else {
            assert!(matches!(early, Err(GoalWriteError::Forbidden)));
            assert_eq!(
                decide_goal_creation_stage(
                    &approvals_repo,
                    &first_actor,
                    request,
                    0,
                    Decision::Approve
                )
                .await
                .unwrap(),
                DecisionOutcome::Pending
            );
            assert_eq!(count().await, 3);
            assert!(matches!(
                decide_goal_creation_stage(
                    &approvals_repo,
                    &second_actor,
                    request,
                    1,
                    Decision::Approve
                )
                .await
                .unwrap(),
                DecisionOutcome::Approved(_)
            ));
        }
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn standalone_goal_measurement_updates_progress_and_saves_repeat_schedule(pool: PgPool) {
    use employee_performance::domain::goals::RepeatFrequency;

    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (first_id, first) = employee(&repo, &pool, company).await;
    let (second_id, second) = employee(&repo, &pool, company).await;
    let (_, unassigned) = employee(&repo, &pool, company).await;
    let today: NaiveDate = sqlx::query_scalar(
        "SELECT (now() AT TIME ZONE time_zone)::date FROM companies WHERE id=$1",
    )
    .bind(company)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut goal = definition(owner, GoalType::Individual, None, vec![]);
    goal.measurement = measured("Measure", None).measurement;
    goal.updater_employee_ids = vec![first_id, second_id, first_id];
    goal.repeat = Some(RepeatFrequency::Daily);
    goal.period = GoalPeriod {
        start: today,
        end: today,
    };
    let id = create_approved_goal(&goals_repo, &actor, goal)
        .await
        .unwrap();
    let (next_start, scheduled): (NaiveDate, NaiveDate) = sqlx::query_as(
        "SELECT next_start,next_scheduled_on FROM goal_series WHERE company_id=$1 AND initial_goal_id=$2",
    ).bind(company).bind(id).fetch_one(&pool).await.unwrap();
    assert_eq!(next_start, today.succ_opt().unwrap());
    assert_eq!(scheduled, today);
    let filter = |mine, needs_update, search: &str| GoalListFilter {
        responsibilities: false,
        cycle_id: None,
        needs_closeout: false,
        goal_type: None,
        parent_goal_id: None,
        search: search.into(),
        mine,
        needs_update,
        offset: 0,
    };
    assert_eq!(
        goals_repo
            .list(&actor, filter(true, true, "goAL"))
            .await
            .unwrap()
            .items[0]
            .id,
        id
    );
    assert!(
        goals_repo
            .list(&unassigned, filter(false, false, ""))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        goals_repo
            .list(&actor, filter(false, false, "missing"))
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let direct = sqlx::query_scalar(
        "SELECT id FROM goal_key_results WHERE goal_id=$1 AND is_goal_measurement",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(matches!(
        record_approved_progress(&goals_repo, &unassigned, progress(id, direct, 20, 0)).await,
        Err(GoalWriteError::Forbidden)
    ));
    record_approved_progress(&goals_repo, &first, progress(id, direct, 20, 0))
        .await
        .unwrap();
    record_approved_progress(&goals_repo, &second, progress(id, direct, 40, 1))
        .await
        .unwrap();
    assert_eq!(
        goals_repo.summary(&actor, id).await.unwrap().progress,
        Some(Decimal::from(40))
    );

    assert!(
        goals_repo
            .list(&actor, filter(true, true, ""))
            .await
            .unwrap()
            .items
            .is_empty()
    );

    let start = NaiveDate::from_ymd_opt(2028, 1, 31).unwrap();
    let end = NaiveDate::from_ymd_opt(2028, 2, 28).unwrap();
    assert_eq!(
        RepeatFrequency::Monthly
            .next_start(GoalPeriod { start, end })
            .unwrap(),
        NaiveDate::from_ymd_opt(2028, 2, 29).unwrap()
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn delegated_progress_uses_owner_branch_approval_and_updates_only_on_decision(pool: PgPool) {
    use employee_performance::application::approvals::{
        Decision, DecisionOutcome, ProgressSubmission, decide_goal_creation_stage,
        submit_goal_progress, submit_goal_progress_batch,
    };

    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, owner_actor) = employee(&repo, &pool, company).await;
    let (delegate, delegate_actor) = employee(&repo, &pool, company).await;
    let (_, outsider) = employee(&repo, &pool, company).await;
    let owner_branch = Uuid::new_v4();
    let delegate_branch = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO branches(id,company_id,name) VALUES($1,$3,'Owners'),($2,$3,'Delegates')",
    )
    .bind(owner_branch)
    .bind(delegate_branch)
    .bind(company)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO work_assignments(id,company_id,employee_id,branch_id,starts_on)
                 VALUES($1,$3,$4,$6,'2000-01-01'),($2,$3,$5,$7,'2000-01-01')",
    )
    .bind(Uuid::new_v4())
    .bind(Uuid::new_v4())
    .bind(company)
    .bind(owner)
    .bind(delegate)
    .bind(owner_branch)
    .bind(delegate_branch)
    .execute(&pool)
    .await
    .unwrap();
    let goal = create_approved_goal(
        &goals_repo,
        &owner_actor,
        definition(
            owner,
            GoalType::Individual,
            None,
            vec![
                measured("Delegated", Some(delegate)),
                measured("Owner only", None),
            ],
        ),
    )
    .await
    .unwrap();
    let rows = goals_repo
        .editable_measurements(&delegate_actor, None)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].result_title.as_deref(), Some("Delegated"));
    assert!(
        goals_repo
            .editable_measurements(&outsider, Some(goal))
            .await
            .unwrap()
            .is_empty()
    );
    let result_id = rows[0].result_id;

    let applied = submit_goal_progress(
        &approvals_repo,
        &delegate_actor,
        progress(goal, result_id, 25, 0),
    )
    .await
    .unwrap();
    assert_eq!(applied, ProgressSubmission::Applied(1));

    let owner_result = result(&pool, goal, "Owner only").await;
    let invalid = submit_goal_progress_batch(
        &approvals_repo,
        &owner_actor,
        vec![
            progress(goal, owner_result, 45, 0),
            progress(goal, result_id, 60, 0),
        ],
    )
    .await;
    assert!(matches!(invalid, Err(GoalWriteError::VersionConflict)));
    assert_eq!(
        goals_repo
            .editable_measurements(&owner_actor, Some(goal))
            .await
            .unwrap()
            .iter()
            .find(|m| m.result_id == owner_result)
            .unwrap()
            .revision,
        0
    );

    let policy = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO approval_policies(id,company_id,branch_id,workflow,enabled)
                 VALUES($1,$3,$4,'goal_progress',true),($2,$3,$5,'goal_progress',false)",
    )
    .bind(policy)
    .bind(Uuid::new_v4())
    .bind(company)
    .bind(owner_branch)
    .bind(delegate_branch)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind) VALUES($1,$2,0,0,'goal_owner')")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    let ProgressSubmission::Pending(request) = submit_goal_progress(
        &approvals_repo,
        &delegate_actor,
        progress(goal, result_id, 65, 1),
    )
    .await
    .unwrap() else {
        panic!("expected owner branch approval");
    };
    let ProgressSubmission::Pending(stale) = submit_goal_progress(
        &approvals_repo,
        &delegate_actor,
        progress(goal, result_id, 75, 1),
    )
    .await
    .unwrap() else {
        panic!("expected second pending request");
    };
    assert_eq!(
        goals_repo
            .editable_measurements(&delegate_actor, Some(goal))
            .await
            .unwrap()[0]
            .current,
        Some(MeasureValue::decimal(Decimal::from(25)))
    );
    assert_eq!(
        decide_goal_creation_stage(&approvals_repo, &owner_actor, request, 0, Decision::Approve)
            .await
            .unwrap(),
        DecisionOutcome::Approved(goal)
    );
    assert!(matches!(
        decide_goal_creation_stage(&approvals_repo, &owner_actor, stale, 0, Decision::Approve)
            .await,
        Err(GoalWriteError::VersionConflict)
    ));
    let state: (String, bool, bool) = sqlx::query_as(
        "SELECT r.status,s.passed,a.approved IS NULL
         FROM goal_creation_requests r
         JOIN goal_creation_request_stages s ON s.company_id=r.company_id AND s.request_id=r.id
         JOIN goal_creation_request_approvers a ON a.company_id=s.company_id AND a.request_id=s.request_id AND a.stage=s.stage
         WHERE r.company_id=$1 AND r.id=$2 AND s.stage=0",
    )
    .bind(company)
    .bind(stale)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(state, ("pending".into(), false, true));
    assert_eq!(
        goals_repo
            .editable_measurements(&delegate_actor, Some(goal))
            .await
            .unwrap()[0]
            .current,
        Some(MeasureValue::decimal(Decimal::from(65)))
    );

    // Even an enabled company default is masked when the owner's branch disables approval.
    sqlx::query(
        "INSERT INTO approval_policies(id,company_id,workflow,enabled)
                 VALUES($1,$2,'goal_progress',true)",
    )
    .bind(Uuid::new_v4())
    .bind(company)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE approval_policies SET enabled=false WHERE company_id=$1 AND id=$2")
        .bind(company)
        .bind(policy)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        submit_goal_progress(
            &approvals_repo,
            &delegate_actor,
            progress(goal, result_id, 70, 2)
        )
        .await
        .unwrap(),
        ProgressSubmission::Applied(3)
    );

    use employee_performance::application::{
        approvals::submit_goal_edit,
        goals::{GoalEdit, GoalResultEdit},
    };
    let responsibilities = || GoalListFilter {
        responsibilities: true,
        mine: false,
        needs_update: false,
        needs_closeout: false,
        cycle_id: None,
        goal_type: None,
        parent_goal_id: None,
        search: String::new(),
        offset: 0,
    };
    let listed = goals_repo
        .list(&delegate_actor, responsibilities())
        .await
        .unwrap();
    assert!(
        listed
            .items
            .iter()
            .any(|row| row.id == goal && row.can_update)
    );
    assert!(goals_repo.detail(&delegate_actor, goal).await.is_ok());

    let details = goals_repo.detail(&owner_actor, goal).await.unwrap();
    let definition = details.definition;
    submit_goal_edit(
        &approvals_repo,
        &owner_actor,
        GoalEdit {
            goal_id: goal,
            expected_version: details.version,
            title: definition.title,
            description: definition.description,
            owner_id: definition.owner_id,
            period: definition.period,
            alignment: definition.alignment,
            cycle_id: definition.cycle_id,
            classification: definition.classification,
            results: Some(
                details
                    .results
                    .into_iter()
                    .map(|row| GoalResultEdit {
                        id: Some(row.id),
                        title: row.title,
                        standalone: row.standalone,
                        measurement: row.measurement,
                        updater_employee_ids: Vec::new(),
                    })
                    .collect(),
            ),
        },
    )
    .await
    .unwrap();

    let listed = goals_repo
        .list(&delegate_actor, responsibilities())
        .await
        .unwrap();
    assert!(!listed.items.iter().any(|row| row.id == goal));
    assert!(matches!(
        goals_repo.detail(&delegate_actor, goal).await,
        Err(GoalWriteError::NotFound)
    ));
    assert!(
        goals_repo
            .editable_measurements(&delegate_actor, Some(goal))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        submit_goal_progress(
            &approvals_repo,
            &delegate_actor,
            progress(goal, result_id, 80, 3)
        )
        .await,
        Err(GoalWriteError::Forbidden)
    ));
    let owner_view = goals_repo.detail(&owner_actor, goal).await.unwrap();
    assert_eq!(owner_view.progress, Some(Decimal::from(35)));
    assert_eq!(owner_view.history.len(), 3);
}

#[sqlx::test(migrations = "./migrations")]
async fn progress_batch_is_reviewed_and_applied_as_one_request(pool: PgPool) {
    use employee_performance::application::approvals::{
        ApprovalRequestReader, BatchProgressSubmission, Decision, DecisionOutcome,
        GoalRequestChange, decide_goal_creation_stage, submit_goal_progress_batch,
    };
    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (reviewer, approver) = employee(&repo, &pool, company).await;
    let goal = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Individual,
            None,
            vec![
                measured("First", None),
                measured("Second", None),
                KeyResultDefinition {
                    title: "Rollup".into(),
                    measurement: None,
                    updater_employee_id: None,
                    updater_employee_ids: vec![],
                },
            ],
        ),
    )
    .await
    .unwrap();
    let rows = goals_repo
        .editable_measurements(&actor, Some(goal))
        .await
        .unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().any(|row| row.measurement.is_none()));
    let policy = Uuid::new_v4();
    sqlx::query("INSERT INTO approval_policies(id,company_id,workflow,enabled) VALUES($1,$2,'goal_progress',true)")
        .bind(policy).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id) VALUES($1,$2,0,0,'employee',$3)")
        .bind(company).bind(policy).bind(reviewer).execute(&pool).await.unwrap();
    let first = result(&pool, goal, "First").await;
    let second = result(&pool, goal, "Second").await;
    let BatchProgressSubmission::Pending(request) = submit_goal_progress_batch(
        &approvals_repo,
        &actor,
        vec![progress(goal, first, 40, 0), progress(goal, second, 60, 0)],
    )
    .await
    .unwrap() else {
        panic!("expected one pending request");
    };
    assert_eq!(
        goals_repo.summary(&actor, goal).await.unwrap().progress,
        Some(Decimal::ZERO)
    );
    let requests = approvals_repo.requests(&approver, true, 0).await.unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].id, request);
    let GoalRequestChange::Progress(changes) = &requests[0].change else {
        panic!("expected progress");
    };
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].0.as_deref(), Some("First"));
    assert_eq!(changes[1].0.as_deref(), Some("Second"));
    assert_eq!(
        decide_goal_creation_stage(&approvals_repo, &approver, request, 0, Decision::Approve)
            .await
            .unwrap(),
        DecisionOutcome::Approved(goal)
    );
    assert_eq!(
        goals_repo.summary(&actor, goal).await.unwrap().progress,
        Some(Decimal::from(50))
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn goal_detail_and_edits_preserve_history_and_respect_approval_versions(pool: PgPool) {
    use employee_performance::application::{
        approvals::{
            ApprovalRequestReader, Decision, DecisionOutcome, GoalRequestChange, SubmissionOutcome,
            decide_goal_creation_stage, submit_goal_edit,
        },
        goals::{GoalEdit, GoalResultEdit},
    };
    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (reviewer, approver) = employee(&repo, &pool, company).await;
    let definition = definition(
        owner,
        GoalType::Individual,
        None,
        vec![measured("Score", None)],
    );
    let period = definition.period;
    let goal = create_approved_goal(&goals_repo, &actor, definition)
        .await
        .unwrap();
    assert!(matches!(
        goals_repo.detail(&approver, goal).await,
        Err(GoalWriteError::NotFound)
    ));
    let key = result(&pool, goal, "Score").await;
    record_approved_progress(&goals_repo, &actor, progress(goal, key, 55, 0))
        .await
        .unwrap();
    let change = |title: &str, expected_version| GoalEdit {
        cycle_id: None,
        classification: None,
        goal_id: goal,
        expected_version,
        title: title.into(),
        description: "Updated description".into(),
        owner_id: owner,
        period,
        alignment: None,
        results: None,
    };
    assert_eq!(
        submit_goal_edit(&approvals_repo, &actor, change("First edit", 1))
            .await
            .unwrap(),
        SubmissionOutcome::Applied(goal)
    );
    let details = goals_repo.detail(&actor, goal).await.unwrap();
    assert_eq!(details.version, 2);
    assert_eq!(details.history.len(), 1);
    assert_eq!(details.progress, Some(Decimal::from(55)));

    let policy = Uuid::new_v4();
    sqlx::query("INSERT INTO approval_policies(id,company_id,workflow,enabled) VALUES($1,$2,'goal_edit',true)")
        .bind(policy).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id) VALUES($1,$2,0,0,'employee',$3)")
        .bind(company).bind(policy).bind(reviewer).execute(&pool).await.unwrap();

    let SubmissionOutcome::Pending(request) =
        submit_goal_edit(&approvals_repo, &actor, change("Approved edit", 2))
            .await
            .unwrap()
    else {
        panic!("expected pending edit");
    };
    let SubmissionOutcome::Pending(stale) =
        submit_goal_edit(&approvals_repo, &actor, change("Stale edit", 2))
            .await
            .unwrap()
    else {
        panic!("expected second pending edit");
    };
    assert_eq!(
        goals_repo
            .detail(&actor, goal)
            .await
            .unwrap()
            .definition
            .title,
        "First edit"
    );
    assert!(approvals_repo.requests(&approver, true, 0).await.unwrap().iter()
        .any(|item| matches!(&item.change, GoalRequestChange::Edit(edit) if edit.title == "Approved edit")));
    assert_eq!(
        decide_goal_creation_stage(&approvals_repo, &approver, request, 0, Decision::Approve)
            .await
            .unwrap(),
        DecisionOutcome::Approved(goal)
    );
    assert!(matches!(
        decide_goal_creation_stage(&approvals_repo, &approver, stale, 0, Decision::Approve).await,
        Err(GoalWriteError::VersionConflict)
    ));
    let details = goals_repo.detail(&actor, goal).await.unwrap();
    assert_eq!(details.definition.title, "Approved edit");
    assert_eq!(details.history.len(), 1);
    assert_eq!(details.results[0].title, "Score");
    let mut edit = change("New targets", details.version);
    edit.results = Some(vec![
        GoalResultEdit {
            id: Some(key),
            title: "Score".into(),
            standalone: false,
            measurement: Some(Measurement::Numeric {
                update_method: Default::default(),
                kind: NumericKind::Number,
                direction: Direction::Increase,
                baseline: Decimal::ZERO,
                target: Decimal::from(200),
            }),
            updater_employee_ids: vec![reviewer],
        },
        GoalResultEdit {
            id: None,
            title: "New measure".into(),
            standalone: false,
            measurement: measured("", None).measurement,
            updater_employee_ids: vec![],
        },
    ]);
    let SubmissionOutcome::Pending(request) = submit_goal_edit(&approvals_repo, &actor, edit)
        .await
        .unwrap()
    else {
        panic!("expected pending measurement edit");
    };
    assert_eq!(
        goals_repo.detail(&actor, goal).await.unwrap().results.len(),
        1
    );
    assert_eq!(
        decide_goal_creation_stage(&approvals_repo, &approver, request, 0, Decision::Approve)
            .await
            .unwrap(),
        DecisionOutcome::Approved(goal)
    );
    let details = goals_repo.detail(&actor, goal).await.unwrap();
    assert_eq!(details.results.len(), 2);
    assert_eq!(details.history.len(), 1);
    let score = details.results.iter().find(|row| row.id == key).unwrap();
    assert_eq!(score.progress, Some(Decimal::new(275, 1)));
    assert_eq!(score.updater_employee_ids, vec![reviewer]);
    let current = goals_repo
        .editable_measurements(&approver, Some(goal))
        .await
        .unwrap();
    assert_eq!(current[0].revision, 2);
    assert_eq!(
        current[0].current,
        Some(MeasureValue::decimal(Decimal::from(55)))
    );
    assert!(matches!(
        record_approved_progress(&goals_repo, &actor, progress(goal, key, 60, 1)).await,
        Err(GoalWriteError::VersionConflict)
    ));

    let mut remove = change("Remove measure", details.version);
    remove.results = Some(vec![GoalResultEdit {
        id: None,
        title: "Replacement".into(),
        standalone: false,
        measurement: measured("", None).measurement,
        updater_employee_ids: vec![],
    }]);
    assert!(matches!(
        submit_goal_edit(&approvals_repo, &actor, remove).await,
        Err(GoalWriteError::ResultInUse)
    ));
}

#[sqlx::test(migrations = "./migrations")]
async fn delta_progress_records_the_change_and_only_applies_it_once_after_approval(pool: PgPool) {
    use employee_performance::{
        application::approvals::{
            ApprovalRequestReader, Decision, DecisionOutcome, GoalRequestChange,
            ProgressSubmission, decide_goal_creation_stage, submit_goal_progress,
        },
        domain::goals::ProgressUpdateMethod,
    };
    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (reviewer, approver) = employee(&repo, &pool, company).await;
    let mut goal = definition(owner, GoalType::Individual, None, vec![]);
    goal.measurement = Some(Measurement::Numeric {
        kind: NumericKind::Number,
        update_method: ProgressUpdateMethod::AddChange,
        direction: Direction::Increase,
        baseline: Decimal::from(20),
        target: Decimal::from(40),
    });
    let id = create_approved_goal(&goals_repo, &actor, goal)
        .await
        .unwrap();
    let result = goals_repo
        .editable_measurements(&actor, Some(id))
        .await
        .unwrap()[0]
        .result_id;
    let delta = |amount, revision| RecordProgress {
        update_method: ProgressUpdateMethod::AddChange,
        ..progress(id, result, amount, revision)
    };
    assert_eq!(
        submit_goal_progress(&approvals_repo, &actor, delta(5, 0))
            .await
            .unwrap(),
        ProgressSubmission::Applied(1)
    );
    let policy = Uuid::new_v4();
    sqlx::query("INSERT INTO approval_policies(id,company_id,workflow,enabled) VALUES($1,$2,'goal_progress',true)")
        .bind(policy).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id) VALUES($1,$2,0,0,'employee',$3)")
        .bind(company).bind(policy).bind(reviewer).execute(&pool).await.unwrap();
    let ProgressSubmission::Pending(request) =
        submit_goal_progress(&approvals_repo, &actor, delta(-2, 1))
            .await
            .unwrap()
    else {
        panic!("expected pending update");
    };
    assert_eq!(
        goals_repo
            .editable_measurements(&actor, Some(id))
            .await
            .unwrap()[0]
            .current,
        Some(MeasureValue::decimal(Decimal::from(25)))
    );
    let requests = approvals_repo.requests(&approver, true, 0).await.unwrap();
    let GoalRequestChange::Progress(changes) = &requests[0].change else {
        panic!("expected progress update");
    };
    assert_eq!(changes[0].1.update_method, ProgressUpdateMethod::AddChange);
    assert_eq!(
        decide_goal_creation_stage(&approvals_repo, &approver, request, 0, Decision::Approve)
            .await
            .unwrap(),
        DecisionOutcome::Approved(id)
    );
    assert!(matches!(
        decide_goal_creation_stage(&approvals_repo, &approver, request, 0, Decision::Approve).await,
        Err(GoalWriteError::VersionConflict)
    ));
    let details = goals_repo.detail(&actor, id).await.unwrap();
    assert_eq!(
        details.history[0].value,
        MeasureValue::decimal(Decimal::from(23))
    );
    assert_eq!(
        details.history[0].change,
        Some(MeasureValue::decimal(Decimal::from(-2)))
    );
    assert_eq!(details.progress, Some(Decimal::from(15)));
}

#[sqlx::test(migrations = "./migrations")]
async fn aligned_children_replace_manual_progress_and_moving_restores_it(pool: PgPool) {
    use employee_performance::application::{approvals::submit_goal_edit, goals::GoalEdit};
    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let mut top = definition(owner, GoalType::Company, None, vec![]);
    top.measurement = measured("Top", None).measurement;
    let root = create_approved_goal(&goals_repo, &actor, top)
        .await
        .unwrap();
    let root_measure = goals_repo
        .editable_measurements(&actor, Some(root))
        .await
        .unwrap()[0]
        .result_id;
    record_approved_progress(&goals_repo, &actor, progress(root, root_measure, 95, 0))
        .await
        .unwrap();
    let team = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Team,
            Some(Alignment {
                parent_goal_id: root,
                parent_result_id: None,
            }),
            vec![measured("Measured", None)],
        ),
    )
    .await
    .unwrap();
    let measure = result(&pool, team, "Measured").await;
    record_approved_progress(&goals_repo, &actor, progress(team, measure, 70, 0))
        .await
        .unwrap();
    let child = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Individual,
            Some(Alignment {
                parent_goal_id: team,
                parent_result_id: Some(measure),
            }),
            vec![measured("Progress", None)],
        ),
    )
    .await
    .unwrap();
    let key = result(&pool, child, "Progress").await;
    record_approved_progress(&goals_repo, &actor, progress(child, key, 30, 0))
        .await
        .unwrap();
    assert_eq!(
        goals_repo.summary(&actor, team).await.unwrap().progress,
        Some(Decimal::from(30))
    );
    assert_eq!(
        goals_repo.summary(&actor, root).await.unwrap().progress,
        Some(Decimal::from(30))
    );
    assert!(
        goals_repo
            .editable_measurements(&actor, Some(team))
            .await
            .unwrap()[0]
            .measurement
            .is_none()
    );
    assert!(matches!(
        record_approved_progress(&goals_repo, &actor, progress(team, measure, 90, 1)).await,
        Err(GoalWriteError::ProgressFromChildren)
    ));
    let detail = goals_repo.detail(&actor, child).await.unwrap();
    submit_goal_edit(
        &approvals_repo,
        &actor,
        GoalEdit {
            cycle_id: None,
            classification: None,
            goal_id: child,
            expected_version: detail.version,
            title: detail.definition.title,
            description: String::new(),
            owner_id: owner,
            period: detail.definition.period,
            alignment: None,
            results: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        goals_repo.summary(&actor, team).await.unwrap().progress,
        Some(Decimal::from(70))
    );
    assert_eq!(
        goals_repo.summary(&actor, root).await.unwrap().progress,
        Some(Decimal::from(70))
    );
    assert_eq!(
        goals_repo.detail(&actor, root).await.unwrap().history[0].value,
        MeasureValue::decimal(Decimal::from(95))
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn backdated_progress_keeps_the_latest_snapshot_and_counts_deltas(pool: PgPool) {
    use employee_performance::{
        application::approvals::{
            Decision, DecisionOutcome, ProgressSubmission, decide_goal_creation_stage,
            submit_goal_progress,
        },
        domain::goals::ProgressUpdateMethod,
    };
    let company = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO companies(id,display_name,legal_name,code,require_individual_progress_date)
                 VALUES($1,'A','A','a',true)",
    )
    .bind(company)
    .execute(&pool)
    .await
    .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let approvals_repo = PostgresApprovals::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let goal = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Individual,
            None,
            vec![measured("Snapshot", None)],
        ),
    )
    .await
    .unwrap();
    let row = &goals_repo
        .editable_measurements(&actor, Some(goal))
        .await
        .unwrap()[0];
    assert!(row.requires_effective_date);
    let today = row.today;
    let yesterday = today.pred_opt().unwrap();
    let update = |amount, revision, date| RecordProgress {
        effective_date: date,
        ..progress(goal, row.result_id, amount, revision)
    };
    assert!(matches!(
        submit_goal_progress(&approvals_repo, &actor, update(80, 0, None)).await,
        Err(GoalWriteError::EffectiveDateRequired)
    ));
    assert!(matches!(
        submit_goal_progress(&approvals_repo, &actor, update(80, 0, today.succ_opt())).await,
        Err(GoalWriteError::InvalidEffectiveDate)
    ));
    assert_eq!(
        submit_goal_progress(&approvals_repo, &actor, update(80, 0, Some(today)))
            .await
            .unwrap(),
        ProgressSubmission::Applied(1)
    );
    assert_eq!(
        submit_goal_progress(&approvals_repo, &actor, update(60, 1, Some(yesterday)))
            .await
            .unwrap(),
        ProgressSubmission::Applied(2)
    );
    let details = goals_repo.detail(&actor, goal).await.unwrap();
    assert_eq!(details.progress, Some(Decimal::from(80)));
    assert_eq!(details.history[1].effective_date, yesterday);
    assert_eq!(
        goals_repo
            .editable_measurements(&actor, Some(goal))
            .await
            .unwrap()[0]
            .current,
        Some(MeasureValue::decimal(Decimal::from(80)))
    );

    let mut direct = definition(owner, GoalType::Individual, None, vec![]);
    direct.measurement = Some(Measurement::Numeric {
        kind: NumericKind::Number,
        update_method: ProgressUpdateMethod::AddChange,
        direction: Direction::Increase,
        baseline: Decimal::ZERO,
        target: Decimal::from(100),
    });
    let delta = create_approved_goal(&goals_repo, &actor, direct)
        .await
        .unwrap();
    let delta_result = goals_repo
        .editable_measurements(&actor, Some(delta))
        .await
        .unwrap()[0]
        .result_id;
    for (amount, revision, date) in [(20, 0, today), (5, 1, yesterday)] {
        submit_goal_progress(
            &approvals_repo,
            &actor,
            RecordProgress {
                effective_date: Some(date),
                update_method: ProgressUpdateMethod::AddChange,
                ..progress(delta, delta_result, amount, revision)
            },
        )
        .await
        .unwrap();
    }
    assert_eq!(
        goals_repo.detail(&actor, delta).await.unwrap().progress,
        Some(Decimal::from(25))
    );
    let team = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Team,
            None,
            vec![measured("Team score", None)],
        ),
    )
    .await
    .unwrap();
    let team_row = &goals_repo
        .editable_measurements(&actor, Some(team))
        .await
        .unwrap()[0];
    assert!(!team_row.requires_effective_date);
    submit_goal_progress(
        &approvals_repo,
        &actor,
        RecordProgress {
            effective_date: Some(yesterday),
            ..progress(team, team_row.result_id, 10, 0)
        },
    )
    .await
    .unwrap();
    assert_eq!(
        goals_repo.detail(&actor, team).await.unwrap().history[0].effective_date,
        today
    );
    let (reviewer, approver) = employee(&repo, &pool, company).await;
    let policy = Uuid::new_v4();
    sqlx::query("INSERT INTO approval_policies(id,company_id,workflow,enabled) VALUES($1,$2,'goal_progress',true)")
        .bind(policy).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required) VALUES($1,$2,0,true)")
        .bind(company).bind(policy).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind,employee_id) VALUES($1,$2,0,0,'employee',$3)")
        .bind(company).bind(policy).bind(reviewer).execute(&pool).await.unwrap();
    let ProgressSubmission::Pending(request) =
        submit_goal_progress(&approvals_repo, &actor, update(45, 2, Some(yesterday)))
            .await
            .unwrap()
    else {
        panic!("expected approval request");
    };
    sqlx::query("UPDATE companies SET require_individual_progress_date=false WHERE id=$1")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        decide_goal_creation_stage(&approvals_repo, &approver, request, 0, Decision::Approve)
            .await
            .unwrap(),
        DecisionOutcome::Approved(goal)
    );
    let details = goals_repo.detail(&actor, goal).await.unwrap();
    assert_eq!(details.progress, Some(Decimal::from(80)));
    assert!(details.history.iter().any(|entry| entry.value
        == MeasureValue::decimal(Decimal::from(45))
        && entry.effective_date == yesterday));
}

#[sqlx::test(migrations = "./migrations")]
async fn company_categories_are_optional_and_subcategories_must_match_the_parent(pool: PgPool) {
    use employee_performance::application::{
        company_data::CompanyDataError,
        goals::GoalClassification,
        settings::{ProgressDateSettings, add_goal_category, update_progress_dates},
    };
    let company = Uuid::new_v4();
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a'),($2,'B','B','b')")
        .bind(company).bind(foreign).execute(&pool).await.unwrap();
    let settings = employee_performance::infrastructure::PostgresSettings::new(pool.clone());
    let repo = PostgresAccess::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    assert!(matches!(
        add_goal_category(&settings, &actor, None, "Operations".into()).await,
        Err(CompanyDataError::Forbidden)
    ));
    assert!(matches!(
        update_progress_dates(&settings, &actor, ProgressDateSettings::default()).await,
        Err(CompanyDataError::Forbidden)
    ));
    sqlx::query("INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,'company_admin')")
        .bind(Uuid::new_v4()).bind(company).bind(actor.membership_id).execute(&pool).await.unwrap();
    let admin = require_company(&repo, actor.user_id, company)
        .await
        .unwrap()
        .unwrap();
    let operations = add_goal_category(&settings, &admin, None, "Operations".into())
        .await
        .unwrap();
    let quality = add_goal_category(&settings, &admin, Some(operations), "Quality".into())
        .await
        .unwrap();
    let people = add_goal_category(&settings, &admin, None, "People".into())
        .await
        .unwrap();
    assert!(matches!(
        add_goal_category(&settings, &admin, Some(quality), "Nested".into()).await,
        Err(CompanyDataError::Invalid)
    ));
    let wrong_tenant = Uuid::new_v4();
    sqlx::query("INSERT INTO goal_categories(id,company_id,name) VALUES($1,$2,'Foreign')")
        .bind(wrong_tenant)
        .bind(foreign)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        goals_repo
            .creation_options(&actor)
            .await
            .unwrap()
            .categories
            .len(),
        3
    );

    for (classification, expected) in [
        (None, (None, None)),
        (
            Some(GoalClassification {
                category_id: operations,
                subcategory_id: None,
            }),
            (Some("Operations"), None),
        ),
        (
            Some(GoalClassification {
                category_id: operations,
                subcategory_id: Some(quality),
            }),
            (Some("Operations"), Some("Quality")),
        ),
    ] {
        let mut goal = definition(owner, GoalType::Individual, None, vec![]);
        goal.classification = classification;
        let id = create_approved_goal(&goals_repo, &actor, goal)
            .await
            .unwrap();
        let detail = goals_repo.detail(&actor, id).await.unwrap();
        assert_eq!(
            (
                detail.category_name.as_deref(),
                detail.subcategory_name.as_deref()
            ),
            expected
        );
    }
    for classification in [
        GoalClassification {
            category_id: people,
            subcategory_id: Some(quality),
        },
        GoalClassification {
            category_id: wrong_tenant,
            subcategory_id: None,
        },
    ] {
        let mut goal = definition(owner, GoalType::Individual, None, vec![]);
        goal.classification = Some(classification);
        assert!(matches!(
            create_approved_goal(&goals_repo, &actor, goal).await,
            Err(GoalWriteError::InvalidCategory)
        ));
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn goal_type_filters_and_direct_children_respect_visibility(pool: PgPool) {
    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (_, colleague) = employee(&repo, &pool, company).await;
    let root = create_approved_goal(
        &goals_repo,
        &actor,
        definition(owner, GoalType::Company, None, vec![]),
    )
    .await
    .unwrap();
    let team = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Team,
            Some(Alignment {
                parent_goal_id: root,
                parent_result_id: None,
            }),
            vec![measured("Target", None)],
        ),
    )
    .await
    .unwrap();
    let private = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Individual,
            Some(Alignment {
                parent_goal_id: team,
                parent_result_id: Some(result(&pool, team, "Target").await),
            }),
            vec![],
        ),
    )
    .await
    .unwrap();

    let filter = |goal_type, parent_goal_id| GoalListFilter {
        responsibilities: false,
        cycle_id: None,
        needs_closeout: false,
        goal_type,
        parent_goal_id,
        search: String::new(),
        mine: false,
        needs_update: false,
        offset: 0,
    };
    let roots = goals_repo
        .list(&actor, filter(Some(GoalType::Company), None))
        .await
        .unwrap();
    assert_eq!(roots.items.len(), 1);
    assert_eq!(roots.items[0].id, root);
    assert!(roots.items[0].has_children);
    let children = goals_repo
        .list(&actor, filter(None, Some(root)))
        .await
        .unwrap();
    assert_eq!(children.items.len(), 1);
    assert_eq!(children.items[0].id, team);
    assert!(children.items[0].has_children);
    let team_children = goals_repo
        .list(&actor, filter(None, Some(team)))
        .await
        .unwrap();
    assert_eq!(team_children.items[0].id, private);
    assert!(
        !goals_repo
            .list(&colleague, filter(Some(GoalType::Team), None))
            .await
            .unwrap()
            .items[0]
            .has_children
    );
    assert!(
        goals_repo
            .list(&colleague, filter(None, Some(team)))
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn goal_cycles_filter_goals_and_closeout_freezes_rollup(pool: PgPool) {
    use employee_performance::application::goals::GoalOutcome;

    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (_, other) = employee(&repo, &pool, company).await;
    let cycle = Uuid::new_v4();
    let mut parent = definition(owner, GoalType::Team, None, vec![]);
    assert!(matches!(
        goals_repo
            .create_cycle(&actor, "Planning".into(), parent.period)
            .await,
        Err(GoalWriteError::Forbidden)
    ));
    sqlx::query("INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on) VALUES($1,$2,'Planning',$3,$4)")
        .bind(cycle).bind(company).bind(parent.period.start).bind(parent.period.end)
        .execute(&pool).await.unwrap();
    parent.cycle_id = Some(cycle);
    let parent = create_approved_goal(&goals_repo, &actor, parent)
        .await
        .unwrap();
    let child = create_approved_goal(
        &goals_repo,
        &actor,
        definition(
            owner,
            GoalType::Individual,
            Some(Alignment {
                parent_goal_id: parent,
                parent_result_id: None,
            }),
            vec![measured("Metric", None)],
        ),
    )
    .await
    .unwrap();
    let metric = result(&pool, child, "Metric").await;
    record_approved_progress(&goals_repo, &actor, progress(child, metric, 40, 0))
        .await
        .unwrap();
    assert!(matches!(
        goals_repo
            .close(&other, parent, GoalOutcome::Achieved, String::new())
            .await,
        Err(GoalWriteError::Forbidden)
    ));
    let (first, second) = tokio::join!(
        goals_repo.close(
            &actor,
            parent,
            GoalOutcome::PartiallyAchieved,
            "Result".into()
        ),
        goals_repo.close(
            &actor,
            parent,
            GoalOutcome::PartiallyAchieved,
            "Result".into()
        ),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    assert!(matches!(
        first.and(second),
        Err(GoalWriteError::CloseoutConflict)
    ));
    record_approved_progress(&goals_repo, &actor, progress(child, metric, 80, 1))
        .await
        .unwrap();
    let detail = goals_repo.detail(&actor, parent).await.unwrap();
    assert_eq!(detail.progress, Some(Decimal::from(40)));
    assert_eq!(detail.closeout.unwrap().outcome, "partially_achieved");
    assert!(!detail.can_edit);
    let goals = goals_repo
        .list(
            &actor,
            GoalListFilter {
                responsibilities: false,
                cycle_id: Some(cycle),
                needs_closeout: false,
                parent_goal_id: None,
                goal_type: None,
                needs_update: false,
                mine: false,
                search: String::new(),
                offset: 0,
            },
        )
        .await
        .unwrap();
    assert_eq!(goals.items.len(), 1);
    assert_eq!(goals.items[0].id, parent);
    assert!(goals.items[0].closed);
    assert_eq!(goals.items[0].progress, Some(Decimal::from(40)));
}

#[sqlx::test(migrations = "./migrations")]
async fn due_cycle_workers_generate_once_and_pause_on_name_conflicts(pool: PgPool) {
    use employee_performance::{
        application::goal_cycle_series::GoalCycleSeriesRepository,
        infrastructure::goal_cycles::PostgresGoalCycles,
    };

    let goal_cycles = PostgresGoalCycles::new(pool.clone());

    let company = Uuid::new_v4();
    let series = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code,time_zone) VALUES($1,'A','A','a','UTC')")
        .bind(company).execute(&pool).await.unwrap();
    let next: NaiveDate = sqlx::query_scalar(
        "INSERT INTO goal_cycle_series(id,company_id,anchor_start,anchor_end,months,interval_days,name_template,next_start)
         VALUES($1,$2,(now() AT TIME ZONE 'UTC')::date-6,(now() AT TIME ZONE 'UTC')::date-6,
                0,7,'Goals {start_date}',(now() AT TIME ZONE 'UTC')::date+1)
         RETURNING next_start",
    )
    .bind(series).bind(company).fetch_one(&pool).await.unwrap();
    let other_company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'B','B','b')")
        .bind(other_company)
        .execute(&pool)
        .await
        .unwrap();
    let access = PostgresAccess::new(pool.clone());
    for (tenant, expected) in [(company, 1), (other_company, 0)] {
        let (_, employee) = employee(&access, &pool, tenant).await;
        assert!(matches!(
            goal_cycles.cycle_series(&employee).await,
            Err(GoalWriteError::Forbidden)
        ));
        sqlx::query("UPDATE access_grants SET role='company_admin' WHERE company_id=$1 AND membership_id=$2")
            .bind(tenant).bind(employee.membership_id).execute(&pool).await.unwrap();
        let admin = require_company(&access, employee.user_id, tenant)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            goal_cycles
                .cycle_series(&admin)
                .await
                .unwrap_or_else(|_| panic!("list goal cycle series"))
                .len(),
            expected
        );
        if tenant == other_company {
            assert!(matches!(
                goal_cycles
                    .update_cycle_series(&admin, series, "Goals {start_date}".into(), true)
                    .await,
                Err(GoalWriteError::NotFound)
            ));
        }
    }
    let (first, second) = tokio::join!(
        goal_cycles.generate_due_cycle(),
        goal_cycles.generate_due_cycle()
    );
    assert_ne!(first.unwrap(), second.unwrap());
    let generated: (String, NaiveDate) = sqlx::query_as(
        "SELECT name, starts_on FROM goal_cycles WHERE company_id=$1 AND series_id=$2",
    )
    .bind(company)
    .bind(series)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(generated, (format!("Goals {next}"), next));
    assert!(!goal_cycles.generate_due_cycle().await.unwrap());

    let other_series = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO goal_cycle_series(id,company_id,anchor_start,anchor_end,months,interval_days,name_template,next_start)
         SELECT $2,company_id,anchor_start,anchor_end,months,interval_days,name_template,$3
         FROM goal_cycle_series WHERE id=$1",
    ).bind(series).bind(other_series).bind(next).execute(&pool).await.unwrap();
    assert!(goal_cycles.generate_due_cycle().await.unwrap());
    let (paused, error): (bool, Option<String>) =
        sqlx::query_as("SELECT paused,error FROM goal_cycle_series WHERE id=$1")
            .bind(other_series)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(paused);
    assert!(error.unwrap().contains(&format!("Goals {next}")));
}

#[sqlx::test(migrations = "./migrations")]
async fn goal_health_uses_approved_rollups_and_owner_check_ins(pool: PgPool) {
    use employee_performance::domain::goal_health::HealthStatus;

    let company = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code,time_zone) VALUES($1,'A','A','a','UTC')")
        .bind(company).execute(&pool).await.unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (_, colleague) = employee(&repo, &pool, company).await;
    let today: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'UTC')::date")
        .fetch_one(&pool)
        .await
        .unwrap();
    let period = GoalPeriod {
        start: today - chrono::Days::new(10),
        end: today + chrono::Days::new(10),
    };
    let mut parent = definition(owner, GoalType::Team, None, vec![]);
    parent.period = period;
    let parent = create_approved_goal(&goals_repo, &actor, parent)
        .await
        .unwrap();
    let mut goal = definition(
        owner,
        GoalType::Individual,
        Some(Alignment {
            parent_goal_id: parent,
            parent_result_id: None,
        }),
        vec![],
    );
    goal.period = period;
    goal.measurement = Some(Measurement::Boolean { target: false });
    let goal = create_approved_goal(&goals_repo, &actor, goal)
        .await
        .unwrap();
    let metric = result(&pool, goal, "Goal").await;

    assert_eq!(
        goals_repo
            .detail(&actor, parent)
            .await
            .unwrap()
            .health
            .unwrap()
            .system_status,
        None
    );
    assert!(
        goals_repo
            .detail(&actor, goal)
            .await
            .unwrap()
            .health
            .unwrap()
            .manual_only
    );
    assert!(matches!(
        goals_repo
            .check_in(
                &colleague,
                parent,
                Some(HealthStatus::OnTrack),
                "Ahead".into()
            )
            .await,
        Err(GoalWriteError::Forbidden)
    ));
    assert!(matches!(
        goals_repo
            .check_in(&actor, goal, Some(HealthStatus::OnTrack), " ".into())
            .await,
        Err(GoalWriteError::Invalid)
    ));
    assert!(
        !goals_repo
            .detail(&colleague, parent)
            .await
            .unwrap()
            .can_check_in
    );
    sqlx::query("UPDATE access_grants SET role='company_admin' WHERE company_id=$1 AND membership_id=$2 AND role='employee'")
        .bind(company).bind(colleague.membership_id).execute(&pool).await.unwrap();
    let admin = require_company(&repo, colleague.user_id, company)
        .await
        .unwrap()
        .unwrap();
    assert!(!admin.policy.has_employee_access());
    assert!(goals_repo.detail(&admin, goal).await.unwrap().can_check_in);
    goals_repo
        .check_in(
            &admin,
            goal,
            Some(HealthStatus::OnTrack),
            "Confirmed with owner".into(),
        )
        .await
        .unwrap();
    assert_eq!(
        goals_repo
            .detail(&actor, goal)
            .await
            .unwrap()
            .health
            .unwrap()
            .owner_status,
        Some(HealthStatus::OnTrack)
    );
    let mut update = progress(goal, metric, 0, 0);
    update.value = MeasureValue::Boolean(true);
    record_approved_progress(&goals_repo, &actor, update)
        .await
        .unwrap();
    assert_eq!(
        goals_repo
            .detail(&actor, parent)
            .await
            .unwrap()
            .health
            .unwrap()
            .system_status,
        Some(HealthStatus::OffTrack)
    );
    let mut update = progress(goal, metric, 0, 1);
    update.value = MeasureValue::Boolean(false);
    record_approved_progress(&goals_repo, &actor, update)
        .await
        .unwrap();
    let boolean = goals_repo.detail(&actor, goal).await.unwrap();
    assert_eq!(boolean.progress, Some(Decimal::from(100)));
    assert_eq!(boolean.health.unwrap().system_status, None);
    goals_repo
        .check_in(
            &actor,
            parent,
            Some(HealthStatus::AtRisk),
            "Upcoming blocker".into(),
        )
        .await
        .unwrap();
    let detail = goals_repo.detail(&actor, parent).await.unwrap();
    let health = detail.health.unwrap();
    assert_eq!(health.owner_status, Some(HealthStatus::AtRisk));
    assert_eq!(health.system_status, Some(HealthStatus::OnTrack));
    assert_eq!(detail.health_history[0].note, "Upcoming blocker");

    let list = goals_repo
        .list(
            &actor,
            GoalListFilter {
                responsibilities: false,
                cycle_id: None,
                needs_closeout: false,
                goal_type: Some(GoalType::Team),
                parent_goal_id: None,
                search: String::new(),
                mine: false,
                needs_update: false,
                offset: 0,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        list.items[0].health.as_ref().unwrap().owner_status,
        Some(HealthStatus::AtRisk)
    );
    goals_repo
        .check_in(&actor, parent, None, String::new())
        .await
        .unwrap();
    let detail = goals_repo.detail(&actor, parent).await.unwrap();
    assert_eq!(detail.health.unwrap().owner_status, None);
    assert_eq!(detail.health_history.len(), 2);
}

#[sqlx::test(migrations = "./migrations")]
async fn goal_report_totals_and_export_share_filters_and_visibility(pool: PgPool) {
    use employee_performance::{
        application::goal_reports::{GoalReportFilter, GoalReportOutput, GoalReportReader},
        domain::goal_health::HealthStatus,
        infrastructure::goal_reports::PostgresGoalReports,
    };

    let company = Uuid::new_v4();
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'Reporting','Reporting','reporting'),($2,'Other','Other','other')")
        .bind(company).bind(foreign).execute(&pool).await.unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let goals_repo = PostgresGoals::new(pool.clone());
    let reports = PostgresGoalReports::new(pool.clone());
    let (owner, actor) = employee(&repo, &pool, company).await;
    let (other, other_actor) = employee(&repo, &pool, company).await;
    let (foreign_owner, foreign_actor) = employee(&repo, &pool, foreign).await;
    let cycle = Uuid::new_v4();
    let mut entry = definition(
        owner,
        GoalType::Individual,
        None,
        vec![measured("Result", None)],
    );
    sqlx::query("INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on) VALUES($1,$2,'Current',$3,$4)")
        .bind(cycle).bind(company).bind(entry.period.start).bind(entry.period.end).execute(&pool).await.unwrap();
    entry.cycle_id = Some(cycle);
    let first = create_approved_goal(&goals_repo, &actor, entry.clone())
        .await
        .unwrap();
    goals_repo
        .check_in(
            &actor,
            first,
            Some(HealthStatus::AtRisk),
            "Private note".into(),
        )
        .await
        .unwrap();
    let metric = result(&pool, first, "Result").await;
    record_approved_progress(&goals_repo, &actor, progress(first, metric, 75, 0))
        .await
        .unwrap();
    let closing = create_approved_goal(&goals_repo, &actor, entry.clone())
        .await
        .unwrap();
    goals_repo
        .close(
            &actor,
            closing,
            employee_performance::application::goals::GoalOutcome::Achieved,
            "Closing note".into(),
        )
        .await
        .unwrap();
    for _ in 0..49 {
        create_approved_goal(&goals_repo, &actor, entry.clone())
            .await
            .unwrap();
    }
    entry.owner_id = other;
    create_approved_goal(&goals_repo, &other_actor, entry.clone())
        .await
        .unwrap();
    entry.cycle_id = None;
    entry.owner_id = foreign_owner;
    create_approved_goal(&goals_repo, &foreign_actor, entry.clone())
        .await
        .unwrap();

    let mut filter = GoalReportFilter {
        cycle: Some(cycle),
        ..Default::default()
    };
    filter.starts_from = Some(entry.period.start + chrono::Days::new(1));
    assert_eq!(
        reports
            .goal_report(&actor, &filter, GoalReportOutput::Page)
            .await
            .unwrap()
            .total,
        0
    );
    filter.starts_from = Some(entry.period.start);
    filter.ends_through = Some(entry.period.end - chrono::Days::new(1));
    assert_eq!(
        reports
            .goal_report(
                &actor,
                &filter,
                GoalReportOutput::Export {
                    include_results: false,
                    include_notes: false
                }
            )
            .await
            .unwrap()
            .total,
        0
    );
    filter.ends_through = Some(entry.period.end);
    let page = reports
        .goal_report(&actor, &filter, GoalReportOutput::Page)
        .await
        .unwrap();
    assert_eq!(page.total, 51);
    assert_eq!(page.rows.len(), 50);
    assert!(page.counts.contains(&("at_risk".into(), 1)));
    assert!(page.counts.contains(&("achieved".into(), 1)));
    assert!(
        page.rows
            .iter()
            .all(|row| row.check_in_note.is_none() && row.closeout_note.is_none())
    );
    filter.offset = 50;
    let last = reports
        .goal_report(&actor, &filter, GoalReportOutput::Page)
        .await
        .unwrap();
    assert_eq!(last.rows.len(), 1);
    assert!(!page.rows.iter().any(|row| row.id == last.rows[0].id));
    let export = reports
        .goal_report(
            &actor,
            &filter,
            GoalReportOutput::Export {
                include_results: true,
                include_notes: true,
            },
        )
        .await
        .unwrap();
    assert_eq!(export.rows.len(), 51);
    assert_eq!(export.results.len(), 51);
    assert!(
        export
            .rows
            .iter()
            .any(|row| row.check_in_note.as_deref() == Some("Private note"))
    );
    assert!(
        export
            .rows
            .iter()
            .any(|row| row.closeout_note.as_deref() == Some("Closing note"))
    );
    filter.status = Some("at_risk".into());
    filter.offset = 0;
    let filtered = reports
        .goal_report(&actor, &filter, GoalReportOutput::Page)
        .await
        .unwrap();
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.rows[0].id, first);
    assert!(
        reports
            .goal_report(&foreign_actor, &filter, GoalReportOutput::Page)
            .await
            .unwrap()
            .rows
            .is_empty()
    );
}
