use chrono::NaiveDate;
use employee_performance::{
    application::{
        access::CompanyContext,
        kpis::{ExistingDraft, KpiError, read_draft, save_draft},
    },
    domain::{
        access::{AccessGrant, AccessPolicy},
        kpis::{Assignment, Draft, DraftIssue},
    },
    infrastructure::kpis::PostgresKpis,
};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

fn draft() -> Draft {
    Draft {
        progress_mode: None,
        name: "Resolution volume".into(),
        description: "Resolved tickets during January".into(),
        unit: "tickets".into(),
        default_target: Decimal::new(10050, 2),
        starts_on: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        ends_on: NaiveDate::from_ymd_opt(2026, 1, 31).unwrap(),
        assignments: vec![],
    }
}

#[test]
fn draft_validation_and_effective_targets() {
    let mut kpi = draft();
    let employee_id = Uuid::new_v4();
    let mut assignment = Assignment {
        employee_id,
        target_override: None,
    };
    assert_eq!(
        assignment.effective_target(kpi.default_target),
        Decimal::new(10050, 2)
    );
    assignment.target_override = Some(Decimal::ZERO);
    assert_eq!(
        assignment.effective_target(kpi.default_target),
        Decimal::ZERO
    );
    kpi.assignments = vec![
        assignment,
        Assignment {
            employee_id,
            target_override: None,
        },
    ];
    assert_eq!(
        kpi.validate(),
        Err(DraftIssue::DuplicateEmployee(employee_id))
    );
    kpi.assignments.pop();
    kpi.name = "  ".into();
    assert_eq!(kpi.validate(), Err(DraftIssue::NameRequired));
    kpi.name = "Resolved tickets".into();
    kpi.unit.clear();
    assert_eq!(kpi.validate(), Err(DraftIssue::UnitRequired));
    kpi.unit = "tickets".into();
    kpi.ends_on = kpi.starts_on.pred_opt().unwrap();
    assert_eq!(kpi.validate(), Err(DraftIssue::InvalidPeriod));
}

fn actor(company_id: Uuid, grant: AccessGrant<Uuid>) -> CompanyContext {
    CompanyContext {
        company_id,
        membership_id: Uuid::new_v4(),
        user_id: Uuid::new_v4(),
        policy: AccessPolicy::new(vec![grant]),
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn drafts_preserve_targets_and_enforce_scope_and_revision(pool: PgPool) {
    let company = Uuid::new_v4();
    let other = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a'),($2,'B','B','b')")
        .bind(company).bind(other).execute(&pool).await.unwrap();
    let inherited = Uuid::from_u128(1);
    let overridden = Uuid::from_u128(2);
    let foreign = Uuid::from_u128(3);
    sqlx::query(
        "INSERT INTO employees(id,company_id,company_employee_id,name)
                 VALUES($1,$4,'001','A'),($2,$4,'002','B'),($3,$5,'001','C')",
    )
    .bind(inherited)
    .bind(overridden)
    .bind(foreign)
    .bind(company)
    .bind(other)
    .execute(&pool)
    .await
    .unwrap();
    let admin = actor(company, AccessGrant::CompanyAdmin);
    let outsider = actor(other, AccessGrant::CompanyAdmin);
    let employee = actor(company, AccessGrant::Employee);
    let repo = PostgresKpis::new(pool);
    assert!(matches!(
        save_draft(&repo, &employee, None, draft()).await,
        Err(KpiError::Forbidden)
    ));

    let mut first = draft();
    first.assignments = vec![
        Assignment {
            employee_id: inherited,
            target_override: None,
        },
        Assignment {
            employee_id: overridden,
            target_override: Some(Decimal::ZERO),
        },
    ];
    let id = save_draft(&repo, &admin, None, first).await.unwrap();
    let saved = read_draft(&repo, &admin, id).await.unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.draft.default_target, Decimal::new(10050, 2));
    assert_eq!(saved.draft.assignments[0].target_override, None);
    assert_eq!(
        saved.draft.assignments[1].target_override,
        Some(Decimal::ZERO)
    );
    assert!(matches!(
        read_draft(&repo, &outsider, id).await,
        Err(KpiError::NotFound)
    ));
    assert!(matches!(
        read_draft(&repo, &employee, id).await,
        Err(KpiError::Forbidden)
    ));

    let version = ExistingDraft {
        id,
        revision: saved.revision,
    };
    let mut invalid = draft();
    invalid.assignments.push(Assignment {
        employee_id: foreign,
        target_override: None,
    });
    assert!(matches!(
        save_draft(&repo, &admin, Some(version), invalid).await,
        Err(KpiError::InvalidEmployee)
    ));
    assert_eq!(
        read_draft(&repo, &admin, id).await.unwrap().draft,
        saved.draft
    );

    let (a, b) = tokio::join!(
        save_draft(&repo, &admin, Some(version), draft()),
        save_draft(&repo, &admin, Some(version), draft())
    );
    assert!(matches!(
        (&a, &b),
        (Ok(_), Err(KpiError::Conflict)) | (Err(KpiError::Conflict), Ok(_))
    ));
    let updated = read_draft(&repo, &admin, id).await.unwrap();
    assert_eq!(updated.revision, 2);
    assert!(updated.draft.assignments.is_empty());
}

#[sqlx::test(migrations = "./migrations")]
async fn submission_snapshots_branch_targets_and_rejects_invalid_routes(pool: PgPool) {
    use employee_performance::application::kpis::{BranchSubmission, submit_draft};

    let company = Uuid::new_v4();
    let inherited = Uuid::from_u128(1);
    let disabled = Uuid::from_u128(2);
    let first = Uuid::from_u128(3);
    let second = Uuid::from_u128(4);
    let mut admin = actor(company, AccessGrant::CompanyAdmin);
    let approver_user = Uuid::new_v4();
    let approver_membership = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO branches(id,company_id,name) VALUES($1,$3,'First'),($2,$3,'Second')")
        .bind(inherited)
        .bind(disabled)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$3,'001','A'),($2,$3,'002','B')")
        .bind(first).bind(second).bind(company).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO users(id,issuer,subject) VALUES($1,'test','admin'),($2,'test','approver')",
    )
    .bind(admin.user_id)
    .bind(approver_user)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_memberships(id,company_id,user_id,employee_id)
        VALUES($1,$2,$3,NULL),($4,$2,$5,$6)",
    )
    .bind(admin.membership_id)
    .bind(company)
    .bind(admin.user_id)
    .bind(approver_membership)
    .bind(approver_user)
    .bind(second)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,'company_admin')")
        .bind(Uuid::new_v4()).bind(company).bind(admin.membership_id).execute(&pool).await.unwrap();
    for (employee, branch) in [(first, inherited), (second, disabled)] {
        sqlx::query(
            "INSERT INTO work_assignments(id,company_id,employee_id,branch_id,starts_on)
            VALUES($1,$2,$3,$4,'2000-01-01')",
        )
        .bind(Uuid::new_v4())
        .bind(company)
        .bind(employee)
        .bind(branch)
        .execute(&pool)
        .await
        .unwrap();
    }
    let policy = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO approval_policies(id,company_id,branch_id,workflow,enabled)
        VALUES($1,$3,NULL,'kpi_creation',true),($2,$3,$4,'kpi_creation',false)",
    )
    .bind(policy)
    .bind(Uuid::new_v4())
    .bind(company)
    .bind(disabled)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO approval_policy_stages(company_id,policy_id,stage,all_required)
        VALUES($1,$2,0,true)",
    )
    .bind(company)
    .bind(policy)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO approval_policy_selectors(company_id,policy_id,stage,ordinal,kind)
        VALUES($1,$2,0,0,'manager')",
    )
    .bind(company)
    .bind(policy)
    .execute(&pool)
    .await
    .unwrap();

    let repo = PostgresKpis::new(pool.clone());
    let mut input = draft();
    input.assignments = vec![
        Assignment {
            employee_id: first,
            target_override: None,
        },
        Assignment {
            employee_id: second,
            target_override: Some(Decimal::ZERO),
        },
    ];
    let id = save_draft(&repo, &admin, None, input).await.unwrap();
    let version = ExistingDraft { id, revision: 1 };
    use employee_performance::{
        application::kpi_reviewers::{self, KpiReviewerRepository, ReviewerChange},
        infrastructure::kpi_reviewers::PostgresKpiReviewers,
    };
    let reviewers = PostgresKpiReviewers::new(pool.clone());
    let reviewer = CompanyContext {
        company_id: company,
        membership_id: approver_membership,
        user_id: approver_user,
        policy: AccessPolicy::new(vec![AccessGrant::Employee]),
    };
    assert!(reviewers.assigned(&reviewer, 0).await.unwrap().is_empty());
    assert!(matches!(
        kpi_reviewers::configuration(&reviewers, &reviewer, id).await,
        Err(KpiError::Forbidden)
    ));
    let configuration = kpi_reviewers::configuration(&reviewers, &admin, id)
        .await
        .unwrap();
    assert_eq!(configuration.candidates.len(), 1);
    assert_eq!(configuration.candidates[0].id, second);
    let foreign_company = Uuid::new_v4();
    let foreign_reviewer = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'Other','Other','other')",
    )
    .bind(foreign_company)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$2,'001','Outside')")
        .bind(foreign_reviewer).bind(foreign_company).execute(&pool).await.unwrap();
    assert!(matches!(
        kpi_reviewers::save(
            &reviewers,
            &admin,
            id,
            ReviewerChange {
                revision: configuration.revision,
                shared_reviewer_id: Some(foreign_reviewer),
                overrides: vec![],
            }
        )
        .await,
        Err(KpiError::InvalidReviewer)
    ));
    let change = || ReviewerChange {
        revision: configuration.revision,
        shared_reviewer_id: Some(second),
        overrides: vec![(first, second)],
    };
    let (first_write, retry_write) = tokio::join!(
        kpi_reviewers::save(&reviewers, &admin, id, change()),
        kpi_reviewers::save(&reviewers, &admin, id, change()),
    );
    assert!(matches!(
        (first_write, retry_write),
        (Ok(()), Err(KpiError::Conflict)) | (Err(KpiError::Conflict), Ok(()))
    ));
    let saved = read_draft(&repo, &admin, id).await.unwrap();
    save_draft(&repo, &admin, Some(version), saved.draft)
        .await
        .unwrap();
    let version = ExistingDraft {
        revision: 2,
        ..version
    };
    let configuration = kpi_reviewers::configuration(&reviewers, &admin, id)
        .await
        .unwrap();
    assert_eq!(configuration.shared_reviewer_id, Some(second));
    assert_eq!(configuration.assignments[0].override_id, Some(second));
    assert!(matches!(
        submit_draft(&repo, &admin, version).await,
        Err(KpiError::InvalidApprovalRoute {branch, stage: Some(0), selector: Some(0)}) if branch == inherited
    ));
    assert_eq!(read_draft(&repo, &admin, id).await.unwrap().revision, 2);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM kpi_branch_requests")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    sqlx::query("UPDATE approval_policy_selectors SET kind='employee',employee_id=$3 WHERE company_id=$1 AND policy_id=$2")
        .bind(company).bind(policy).bind(second).execute(&pool).await.unwrap();

    assert_eq!(
        submit_draft(&repo, &admin, version).await.unwrap(),
        vec![
            BranchSubmission {
                branch_id: inherited,
                requires_approval: true
            },
            BranchSubmission {
                branch_id: disabled,
                requires_approval: false
            },
        ]
    );
    assert_eq!(
        sqlx::query_as::<_, (Uuid, String)>(
            "SELECT branch_id,status FROM kpi_branch_requests ORDER BY branch_id"
        )
        .fetch_all(&pool)
        .await
        .unwrap(),
        vec![(inherited, "pending".into()), (disabled, "active".into())]
    );
    assert_eq!(
        sqlx::query_as::<_, (Uuid, Decimal)>(
            "SELECT employee_id,submitted_target FROM kpi_assignments ORDER BY employee_id"
        )
        .fetch_all(&pool)
        .await
        .unwrap(),
        vec![(first, Decimal::new(10050, 2)), (second, Decimal::ZERO)]
    );
    assert_eq!(
        sqlx::query_scalar::<_, Uuid>("SELECT employee_id FROM kpi_branch_approvers")
            .fetch_one(&pool)
            .await
            .unwrap(),
        second
    );
    assert!(matches!(
        save_draft(
            &repo,
            &admin,
            Some(ExistingDraft {
                revision: 3,
                ..version
            }),
            draft()
        )
        .await,
        Err(KpiError::Conflict)
    ));
    assert!(matches!(
        submit_draft(&repo, &admin, version).await,
        Err(KpiError::Conflict)
    ));
    use employee_performance::{
        application::{
            approvals::Decision,
            kpis::{BranchDecision, BranchRequestKey, KpiBranchApprovalRepository},
        },
        infrastructure::kpi_approvals::PostgresKpiApprovals,
    };
    let approvals = PostgresKpiApprovals::new(pool.clone());
    let approver = CompanyContext {
        company_id: company,
        membership_id: approver_membership,
        user_id: approver_user,
        policy: AccessPolicy::new(vec![AccessGrant::Employee]),
    };
    let key = BranchRequestKey {
        kpi_id: id,
        branch_id: inherited,
    };
    use employee_performance::{
        application::kpis::{KpiWorkspaceReader, PendingApproval},
        infrastructure::kpi_workspace::PostgresKpiWorkspace,
    };
    let workspace = PostgresKpiWorkspace::new(pool.clone());
    let outcomes = workspace.branch_outcomes(&admin, id).await.unwrap();
    assert_eq!(outcomes[0].status, BranchDecision::Pending);
    assert_eq!(outcomes[1].assignments[0].effective_target, Decimal::ZERO);
    assert!(matches!(
        workspace.branch_outcomes(&approver, id).await,
        Err(KpiError::Forbidden)
    ));
    let inbox = workspace.approval_inbox(&approver, 0).await.unwrap();
    assert_eq!(inbox.len(), 1);
    assert!(
        matches!(inbox[0].approval, PendingApproval::Branch(key) if key.branch_id == inherited)
    );
    let assigned = workspace.my_assignments(&approver, 0).await.unwrap();
    assert_eq!(assigned.len(), 1);
    assert_eq!(assigned[0].effective_target, Decimal::ZERO);
    assert!(
        workspace
            .approval_inbox(&admin, 0)
            .await
            .unwrap()
            .is_empty()
    );
    let visible = reviewers.assigned(&reviewer, 0).await.unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].employee.id, second);
    let request = approvals.branch_approval(&approver, key).await.unwrap();
    assert_eq!(request.targets.len(), 1);
    assert_eq!(request.targets[0].employee_id, first);
    assert_eq!(request.targets[0].company_employee_id, "001");
    assert_eq!(request.targets[0].target, Decimal::new(10050, 2));
    assert_eq!(request.eligible_stages, vec![0]);
    let cleared_branch = BranchRequestKey {
        branch_id: disabled,
        ..key
    };
    assert!(matches!(
        approvals.branch_approval(&approver, cleared_branch).await,
        Err(KpiError::NotFound)
    ));
    assert_eq!(
        approvals
            .branch_approval(&admin, cleared_branch)
            .await
            .unwrap()
            .status,
        BranchDecision::Active
    );
    let (a, b) = tokio::join!(
        approvals.decide_branch(&approver, key, None, Decision::Approve),
        approvals.decide_branch(&approver, key, None, Decision::Approve),
    );
    assert!(matches!(
        (a, b),
        (Ok(BranchDecision::Active), Err(KpiError::Conflict))
            | (Err(KpiError::Conflict), Ok(BranchDecision::Active))
    ));

    sqlx::query("UPDATE approval_policies SET parallel=true WHERE id=$1")
        .bind(policy)
        .execute(&pool)
        .await
        .unwrap();
    let mut retry = draft();
    retry.assignments = vec![
        Assignment {
            employee_id: first,
            target_override: None,
        },
        Assignment {
            employee_id: second,
            target_override: None,
        },
    ];
    let visible = reviewers.assigned(&reviewer, 0).await.unwrap();
    assert_eq!(visible.len(), 2);
    assert!(visible.iter().any(|row| row.employee.id == first));
    let current = kpi_reviewers::configuration(&reviewers, &admin, id)
        .await
        .unwrap();
    kpi_reviewers::save(
        &reviewers,
        &admin,
        id,
        ReviewerChange {
            revision: current.revision,
            shared_reviewer_id: None,
            overrides: vec![(first, second)],
        },
    )
    .await
    .unwrap();
    assert_eq!(reviewers.assigned(&reviewer, 0).await.unwrap().len(), 1);
    let current = kpi_reviewers::configuration(&reviewers, &admin, id)
        .await
        .unwrap();
    kpi_reviewers::save(
        &reviewers,
        &admin,
        id,
        ReviewerChange {
            revision: current.revision,
            shared_reviewer_id: None,
            overrides: vec![],
        },
    )
    .await
    .unwrap();
    assert!(reviewers.assigned(&reviewer, 0).await.unwrap().is_empty());
    let retry_id = save_draft(&repo, &admin, None, retry).await.unwrap();
    let configuration = kpi_reviewers::configuration(&reviewers, &admin, retry_id)
        .await
        .unwrap();
    kpi_reviewers::save(
        &reviewers,
        &admin,
        retry_id,
        ReviewerChange {
            revision: configuration.revision,
            shared_reviewer_id: None,
            overrides: vec![(first, second)],
        },
    )
    .await
    .unwrap();
    let configuration = kpi_reviewers::configuration(&reviewers, &admin, retry_id)
        .await
        .unwrap();
    let mut edited = read_draft(&repo, &admin, retry_id).await.unwrap().draft;
    let removed = edited.assignments.remove(0);
    save_draft(
        &repo,
        &admin,
        Some(ExistingDraft {
            id: retry_id,
            revision: 1,
        }),
        edited,
    )
    .await
    .unwrap();
    assert!(matches!(
        kpi_reviewers::save(
            &reviewers,
            &admin,
            retry_id,
            ReviewerChange {
                revision: configuration.revision,
                shared_reviewer_id: Some(second),
                overrides: vec![],
            }
        )
        .await,
        Err(KpiError::Conflict)
    ));
    let mut edited = read_draft(&repo, &admin, retry_id).await.unwrap().draft;
    edited.assignments.push(removed);
    save_draft(
        &repo,
        &admin,
        Some(ExistingDraft {
            id: retry_id,
            revision: 2,
        }),
        edited,
    )
    .await
    .unwrap();
    let configuration = kpi_reviewers::configuration(&reviewers, &admin, retry_id)
        .await
        .unwrap();
    assert!(
        configuration
            .assignments
            .iter()
            .all(|row| row.override_id.is_none())
    );
    submit_draft(
        &repo,
        &admin,
        ExistingDraft {
            id: retry_id,
            revision: 3,
        },
    )
    .await
    .unwrap();
    let key = BranchRequestKey {
        kpi_id: retry_id,
        ..key
    };
    assert!(matches!(
        approvals
            .decide_branch(&approver, key, None, Decision::Reject)
            .await,
        Err(KpiError::StageRequired)
    ));
    assert_eq!(
        approvals
            .decide_branch(&approver, key, Some(0), Decision::Reject)
            .await
            .unwrap(),
        BranchDecision::Rejected
    );
    let cleared_branch = BranchRequestKey {
        branch_id: disabled,
        ..key
    };
    assert_eq!(
        approvals
            .branch_approval(&admin, cleared_branch)
            .await
            .unwrap()
            .status,
        BranchDecision::Active
    );

    use employee_performance::{
        application::kpis::{
            KpiTargetApprovalRepository, TargetChange, TargetDecision, TargetSubmission,
            propose_target,
        },
        infrastructure::kpi_targets::PostgresKpiTargets,
    };
    let targets = PostgresKpiTargets::new(pool.clone());
    let direct = TargetChange {
        kpi_id: id,
        employee_id: second,
        expected_revision: 1,
        target_override: None,
    };
    assert!(matches!(
        propose_target(&targets, &admin, direct).await,
        Ok(TargetSubmission::Applied(_))
    ));
    assert!(matches!(
        propose_target(&targets, &admin, direct).await,
        Err(KpiError::Conflict)
    ));
    assert_eq!(
        sqlx::query_as::<_, (Option<Decimal>, i64, Decimal)>(
            "SELECT target_override,target_revision,submitted_target FROM kpi_assignments WHERE kpi_id=$1 AND employee_id=$2"
        ).bind(id).bind(second).fetch_one(&pool).await.unwrap(),
        (None, 2, Decimal::ZERO),
    );

    sqlx::query(
        "UPDATE approval_policies SET workflow='kpi_target_change',branch_id=$2 WHERE id=$1",
    )
    .bind(policy)
    .bind(inherited)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE work_assignments SET branch_id=$3 WHERE company_id=$1 AND employee_id=$2")
        .bind(company)
        .bind(first)
        .bind(disabled)
        .execute(&pool)
        .await
        .unwrap();
    let change = TargetChange {
        kpi_id: id,
        employee_id: first,
        expected_revision: 1,
        target_override: Some(Decimal::ZERO),
    };
    let (a, b) = tokio::join!(
        propose_target(&targets, &admin, change),
        propose_target(&targets, &admin, change),
    );
    let revision_id = match (a, b) {
        (Ok(TargetSubmission::Pending(id)), Err(KpiError::Conflict))
        | (Err(KpiError::Conflict), Ok(TargetSubmission::Pending(id))) => id,
        result => panic!("expected a single pending revision, got {result:?}"),
    };
    assert_eq!(
        sqlx::query_as::<_, (Uuid, Decimal, Decimal)>(
            "SELECT branch_id,previous_target,proposed_target FROM kpi_target_revisions WHERE id=$1"
        )
        .bind(revision_id)
        .fetch_one(&pool)
        .await
        .unwrap(),
        (inherited, Decimal::new(10050, 2), Decimal::ZERO),
    );
    assert_eq!(
        sqlx::query_as::<_, (Option<Decimal>, i64)>(
            "SELECT target_override,target_revision FROM kpi_assignments WHERE kpi_id=$1 AND employee_id=$2"
        ).bind(id).bind(first).fetch_one(&pool).await.unwrap(),
        (None, 1),
    );

    let inbox = workspace.approval_inbox(&approver, 0).await.unwrap();
    assert_eq!(inbox.len(), 1);
    assert!(matches!(inbox[0].approval, PendingApproval::TargetRevision(id) if id == revision_id));
    let outcomes = workspace.branch_outcomes(&admin, id).await.unwrap();
    let target = &outcomes[0].assignments[0];
    assert_eq!(target.pending_revision_id, Some(revision_id));
    assert_eq!(target.effective_target, Decimal::new(10050, 2));
    let pending = targets
        .target_approval(&approver, revision_id)
        .await
        .unwrap();
    assert_eq!(pending.previous_target, Decimal::new(10050, 2));
    assert_eq!(pending.proposed_target, Decimal::ZERO);
    assert_eq!(pending.eligible_stages, vec![0]);
    let (a, b) = tokio::join!(
        targets.decide_target(&approver, revision_id, Some(0), Decision::Approve),
        targets.decide_target(&approver, revision_id, Some(0), Decision::Approve),
    );
    assert!(matches!(
        (a, b),
        (Ok(TargetDecision::Applied), Err(KpiError::Conflict))
            | (Err(KpiError::Conflict), Ok(TargetDecision::Applied))
    ));
    let reset = TargetChange {
        expected_revision: 2,
        target_override: None,
        ..change
    };
    let TargetSubmission::Pending(reset_id) =
        propose_target(&targets, &admin, reset).await.unwrap()
    else {
        panic!("expected an approval request to reset the override")
    };
    assert_eq!(
        targets
            .decide_target(&approver, reset_id, Some(0), Decision::Reject)
            .await
            .unwrap(),
        TargetDecision::Rejected
    );
    assert_eq!(
        sqlx::query_as::<_, (Option<Decimal>, i64, Decimal)>(
            "SELECT target_override,target_revision,submitted_target FROM kpi_assignments WHERE kpi_id=$1 AND employee_id=$2"
        ).bind(id).bind(first).fetch_one(&pool).await.unwrap(),
        (Some(Decimal::ZERO), 2, Decimal::new(10050, 2)),
    );
    let TargetSubmission::Pending(reset_id) =
        propose_target(&targets, &admin, reset).await.unwrap()
    else {
        panic!("expected a new approval request after rejection")
    };
    assert_eq!(
        targets
            .decide_target(&approver, reset_id, Some(0), Decision::Approve)
            .await
            .unwrap(),
        TargetDecision::Applied
    );
    assert_eq!(
        sqlx::query_as::<_, (Option<Decimal>, i64)>(
            "SELECT target_override,target_revision FROM kpi_assignments WHERE kpi_id=$1 AND employee_id=$2"
        ).bind(id).bind(first).fetch_one(&pool).await.unwrap(),
        (None, 3),
    );

    admin.policy = AccessPolicy::new(vec![AccessGrant::Employee]);
    assert!(matches!(
        submit_draft(&repo, &admin, version).await,
        Err(KpiError::Forbidden)
    ));
}

#[sqlx::test(migrations = "./migrations")]
async fn check_ins_preserve_dates_targets_and_delegated_access(pool: PgPool) {
    use employee_performance::{
        application::{
            kpi_check_ins::{
                AssignmentKey, CheckInInput, KpiCheckInRepository, KpiUpdaterRepository, record,
            },
            kpis::submit_draft,
        },
        domain::kpi_check_ins::ProgressMode,
        infrastructure::kpi_check_ins::PostgresKpiCheckIns,
    };

    let company = Uuid::new_v4();
    let branch = Uuid::new_v4();
    let assignee = Uuid::from_u128(1);
    let delegate = Uuid::from_u128(2);
    let admin = actor(company, AccessGrant::CompanyAdmin);
    let owner = actor(company, AccessGrant::Employee);
    let updater = actor(company, AccessGrant::Employee);
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a')")
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO branches(id,company_id,name) VALUES($1,$2,'Branch')")
        .bind(branch)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    for (id, name) in [(assignee, "Owner"), (delegate, "Delegate")] {
        sqlx::query(
            "INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$2,$3,$3)",
        )
        .bind(id)
        .bind(company)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO work_assignments(id,company_id,employee_id,branch_id,starts_on) VALUES($1,$2,$3,$4,'2000-01-01')")
            .bind(Uuid::new_v4()).bind(company).bind(id).bind(branch).execute(&pool).await.unwrap();
    }
    for (actor, id, role) in [
        (&admin, None, "company_admin"),
        (&owner, Some(assignee), "employee"),
        (&updater, Some(delegate), "employee"),
    ] {
        sqlx::query("INSERT INTO users(id,issuer,subject) VALUES($1,'test',$2)")
            .bind(actor.user_id)
            .bind(role.to_owned() + &actor.user_id.to_string())
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO company_memberships(id,company_id,user_id,employee_id) VALUES($1,$2,$3,$4)")
            .bind(actor.membership_id).bind(company).bind(actor.user_id).bind(id).execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,$4)",
        )
        .bind(Uuid::new_v4())
        .bind(company)
        .bind(actor.membership_id)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    }
    let drafts = PostgresKpis::new(pool.clone());
    let check_ins = PostgresKpiCheckIns::new(pool.clone());
    for mode in [ProgressMode::LatestValue, ProgressMode::Accumulate] {
        let mut input = draft();
        input.progress_mode = Some(mode);
        input.assignments.push(Assignment {
            employee_id: assignee,
            target_override: None,
        });
        let kpi_id = save_draft(&drafts, &admin, None, input).await.unwrap();
        let key = AssignmentKey {
            kpi_id,
            employee_id: assignee,
        };
        let configuration = check_ins.updaters(&admin, key).await.unwrap();
        assert_eq!(configuration.updater_ids, vec![assignee]);
        assert!(
            check_ins
                .updatable(&owner, 0)
                .await
                .unwrap()
                .iter()
                .all(|row| row.key.kpi_id != kpi_id)
        );
        let (a, b) = tokio::join!(
            check_ins.replace_updaters(
                &admin,
                key,
                configuration.revision,
                vec![assignee, delegate]
            ),
            check_ins.replace_updaters(
                &admin,
                key,
                configuration.revision,
                vec![assignee, delegate]
            ),
        );
        assert!(matches!(
            (a, b),
            (Ok(()), Err(KpiError::Conflict)) | (Err(KpiError::Conflict), Ok(()))
        ));
        let mut update = read_draft(&drafts, &admin, kpi_id).await.unwrap().draft;
        update.progress_mode = None;
        save_draft(
            &drafts,
            &admin,
            Some(ExistingDraft {
                id: kpi_id,
                revision: 1,
            }),
            update,
        )
        .await
        .unwrap();
        assert_eq!(
            read_draft(&drafts, &admin, kpi_id)
                .await
                .unwrap()
                .draft
                .progress_mode,
            Some(mode)
        );
        assert_eq!(
            check_ins.updaters(&admin, key).await.unwrap().updater_ids,
            vec![assignee, delegate]
        );
        submit_draft(
            &drafts,
            &admin,
            ExistingDraft {
                id: kpi_id,
                revision: 2,
            },
        )
        .await
        .unwrap();
        let empty = check_ins.history(&owner, key, 0).await.unwrap();
        assert_eq!(empty.current_actual, None);
        let entry = |day, value| CheckInInput {
            actual: Decimal::from(value),
            effective_on: NaiveDate::from_ymd_opt(2026, 1, day).unwrap(),
            note: None,
            evidence_url: None,
        };
        record(&check_ins, &owner, key, entry(20, 12))
            .await
            .unwrap();
        record(&check_ins, &updater, key, entry(15, 8))
            .await
            .unwrap();
        record(&check_ins, &updater, key, entry(20, -2))
            .await
            .unwrap();
        assert!(matches!(
            record(
                &check_ins,
                &owner,
                key,
                CheckInInput {
                    effective_on: empty.today.succ_opt().unwrap(),
                    ..entry(20, 1)
                }
            )
            .await,
            Err(KpiError::InvalidCheckInDate)
        ));
        let history = check_ins.history(&owner, key, 0).await.unwrap();
        assert_eq!(
            history.current_actual,
            Some(Decimal::from(match mode {
                ProgressMode::LatestValue => -2,
                ProgressMode::Accumulate => 18,
            }))
        );
        assert_eq!(history.entries.len(), 3);
        assert_eq!(history.entries[0].author.id, delegate);
        assert_eq!(history.entries[0].target, Decimal::new(10050, 2));
        let current = check_ins.updaters(&admin, key).await.unwrap();
        check_ins
            .replace_updaters(&admin, key, current.revision, vec![])
            .await
            .unwrap();
        assert!(matches!(
            check_ins.history(&updater, key, 0).await,
            Err(KpiError::NotFound)
        ));
        assert!(matches!(
            record(&check_ins, &owner, key, entry(21, 0)).await,
            Err(KpiError::Forbidden)
        ));
        assert!(!check_ins.history(&owner, key, 0).await.unwrap().can_submit);
        assert!(check_ins.updatable(&updater, 0).await.unwrap().is_empty());
    }
}
