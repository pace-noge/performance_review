use chrono::{Days, NaiveDate};
use employee_performance::domain::review_period_recurrence::PeriodRepeat;
use employee_performance::{
    application::{
        access::{CompanyContext, require_company},
        review_cycles::{ReviewCyclesRepository, save_review_cycle, save_review_period},
        review_period_series::{ReviewPeriodSeriesRepository, create_review_period_series},
        review_templates::TemplateError,
    },
    domain::{
        review_cycles::{
            CycleDefaults, PeriodConfig, ReviewCycleInput, ReviewPeriodInput, RoleTemplate, Stage,
            SubmissionOrder, validate_period,
        },
        review_templates::ReviewerRole,
    },
    infrastructure::{
        PostgresReviewReviewerSetup, access::PostgresAccess, review_cycles::PostgresReviewCycles,
        review_period_series::PostgresReviewPeriodSeries, review_releases::PostgresReviewReleases,
    },
};
use sqlx::PgPool;
use uuid::Uuid;

async fn actor(repo: &PostgresAccess, pool: &PgPool, company: Uuid, role: &str) -> CompanyContext {
    let user = Uuid::new_v4();
    let member = Uuid::new_v4();
    sqlx::query("INSERT INTO users(id,issuer,subject) VALUES($1,'review-cycle-test',$2)")
        .bind(user)
        .bind(user.to_string())
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO company_memberships(id,company_id,user_id) VALUES($1,$2,$3)")
        .bind(member)
        .bind(company)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,$4)")
        .bind(Uuid::new_v4())
        .bind(company)
        .bind(member)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    require_company(repo, user, company).await.unwrap().unwrap()
}

fn required<T>(result: Result<T, TemplateError>) -> T {
    match result {
        Ok(value) => value,
        Err(TemplateError::Storage(message)) => panic!("{message}"),
        Err(TemplateError::Invalid(issues)) => panic!("{issues:?}"),
        Err(_) => panic!("unexpected authorization or conflict error"),
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn cycle_drafts_are_tenant_scoped_and_repeat_once_when_due(pool: PgPool) {
    let company = Uuid::new_v4();
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code,time_zone) VALUES($1,'First','First','first','UTC'),($2,'Other','Other','other','UTC')")
        .bind(company).bind(foreign).execute(&pool).await.unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let drafts = PostgresReviewCycles::new(pool.clone());
    let admin = actor(&repo, &pool, company, "company_admin").await;
    let other = actor(&repo, &pool, foreign, "company_admin").await;
    let employee = actor(&repo, &pool, company, "employee").await;
    let template = Uuid::new_v4();
    sqlx::query("INSERT INTO review_templates(id,company_id) VALUES($1,$2)")
        .bind(template)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO review_template_versions(company_id,template_id,version,definition) VALUES($1,$2,1,'{\"name\":\"Manager questions\"}'::jsonb)")
        .bind(company).bind(template).execute(&pool).await.unwrap();
    let roles = vec![RoleTemplate {
        role: ReviewerRole::Manager,
        template_id: template,
        version: 1,
    }];
    let input = ReviewCycleInput {
        name: "Annual review".into(),
        defaults: CycleDefaults { employees: vec![] },
    };
    let cycle = required(save_review_cycle(&drafts, &admin, None, input.clone()).await);
    assert!(matches!(
        drafts.review_cycles(&employee, 0).await,
        Err(TemplateError::Forbidden)
    ));
    assert!(matches!(
        drafts.review_periods(&other, cycle, 0).await,
        Err(TemplateError::NotFound)
    ));
    assert!(matches!(
        save_review_cycle(&drafts, &admin, Some((cycle, 99)), input).await,
        Err(TemplateError::Conflict)
    ));

    let today: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'UTC')::date")
        .fetch_one(&pool)
        .await
        .unwrap();
    let end = today - Days::new(31);
    let mut period = ReviewPeriodInput {
        name: "One-off".into(),
        evaluation_start: end,
        evaluation_end: end,
        config: PeriodConfig {
            peer_nomination: None,
            role_settings: None,
            goal_cycle_id: None,
            final_legend: None,
            employees: vec![],
            roles,
            order: SubmissionOrder::InOrder,
            stages: vec![Stage {
                opens_on: end + Days::new(1),
                due_on: end + Days::new(5),
                roles: vec![ReviewerRole::Manager],
            }],
        },
    };
    assert!(matches!(
        save_review_period(&drafts, &admin, cycle, None, period.clone()).await,
        Err(TemplateError::Invalid(_))
    ));
    sqlx::query("UPDATE review_template_versions SET published_at=now() WHERE template_id=$1")
        .bind(template)
        .execute(&pool)
        .await
        .unwrap();
    let one_off = required(save_review_period(&drafts, &admin, cycle, None, period.clone()).await);
    let local_goals = Uuid::new_v4();
    let foreign_goals = Uuid::new_v4();
    sqlx::query("INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on) VALUES($1,$2,'Review goals',$5,$5),($3,$4,'Foreign goals',$5,$5)")
        .bind(local_goals).bind(company).bind(foreign_goals).bind(foreign).bind(end)
        .execute(&pool).await.unwrap();
    let mut configured = period.clone();
    configured.config.role_settings = Some(vec![
        employee_performance::domain::review_cycles::RoleSettings {
            role: ReviewerRole::Manager,
            opens_on: today,
            due_on: today + Days::new(5),
            goal_mode: employee_performance::domain::review_cycles::GoalMode::Context,
            goal_cycle_id: Some(foreign_goals),
            goal_weight: None,
            role_weight: None,
        },
    ]);
    assert!(matches!(
        save_review_period(
            &drafts,
            &admin,
            cycle,
            Some((one_off, 1)),
            configured.clone()
        )
        .await,
        Err(TemplateError::Invalid(_))
    ));
    configured.config.role_settings.as_mut().unwrap()[0].goal_cycle_id = None;
    configured.config.goal_cycle_id = Some(local_goals);
    required(save_review_period(&drafts, &admin, cycle, Some((one_off, 1)), configured).await);
    let updated = required(drafts.review_periods(&admin, cycle, 0).await)
        .pop()
        .unwrap();
    assert!(updated.data.config.goal_cycle_id.is_none());
    assert_eq!(
        updated.data.config.role_settings.unwrap()[0].goal_cycle_id,
        Some(local_goals)
    );
    period.config.stages[0].roles.push(ReviewerRole::Manager);
    assert!(!validate_period(&period).is_empty());
    period.config.stages[0].roles.pop();
    let repeat = PeriodRepeat {
        months: 0,
        interval_days: 30,
        lead_days: 1,
        name_template: "Review {start_date}".into(),
    };
    let next = repeat.occurrence(&period, 1).unwrap();
    assert_eq!(next.generate_on, today - Days::new(1));
    assert_eq!(next.period.config.stages[0].opens_on, today);
    let series = PostgresReviewPeriodSeries::new(pool.clone());
    let first = required(create_review_period_series(&series, &admin, cycle, period, repeat).await);
    let (a, b) = tokio::join!(
        series.generate_due_review_period(),
        series.generate_due_review_period()
    );
    assert_ne!(required(a), required(b));
    let rows = required(drafts.review_periods(&admin, cycle, 0).await);
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().any(|row| row.id == first));
    assert!(rows.iter().any(|row| row.id == one_off));
    assert!(rows.iter().all(|row| row.state == "draft"));
    assert!(!required(series.generate_due_review_period().await));
    assert_eq!(
        required(series.review_period_series(&admin, cycle).await).len(),
        1
    );
}

#[test]
fn period_averages_peer_submissions_before_weighting_and_scores_goals_once() {
    use employee_performance::domain::{
        review_cycles::{GoalMode, RoleSettings},
        review_period_scoring::{PeriodScore, combined_score},
        review_templates::{LegendColor, ScoreBand},
    };
    use rust_decimal::Decimal;

    let start = NaiveDate::from_ymd_opt(2027, 4, 1).unwrap();
    let end = start + Days::new(14);
    let settings = vec![
        (
            ReviewerRole::Manager,
            60,
            GoalMode::Score,
            Some(Decimal::from(30)),
        ),
        (ReviewerRole::Peer, 20, GoalMode::Off, None),
        (ReviewerRole::Evaluator, 20, GoalMode::Context, None),
    ]
    .into_iter()
    .map(|(role, weight, goal_mode, goal_weight)| RoleSettings {
        role,
        opens_on: start,
        due_on: end,
        goal_mode,
        goal_cycle_id: (goal_mode != GoalMode::Off).then(Uuid::new_v4),
        goal_weight,
        role_weight: Some(Decimal::from(weight)),
    })
    .collect::<Vec<_>>();
    let config = PeriodConfig {
        peer_nomination: None,
        employees: vec![],
        order: SubmissionOrder::Parallel,
        stages: vec![Stage {
            opens_on: start,
            due_on: end,
            roles: settings.iter().map(|row| row.role).collect(),
        }],
        roles: settings
            .iter()
            .map(|row| RoleTemplate {
                role: row.role,
                template_id: Uuid::new_v4(),
                version: 1,
            })
            .collect(),
        role_settings: Some(settings),
        goal_cycle_id: None,
        final_legend: Some(
            [0, 60, 75, 85, 95]
                .into_iter()
                .enumerate()
                .map(|(index, minimum)| ScoreBand {
                    minimum: Decimal::from(minimum),
                    label: (index + 1).to_string(),
                    description: String::new(),
                    color: LegendColor::try_from("#2563EB".to_owned()).unwrap(),
                })
                .collect(),
        ),
    };
    let mut period = ReviewPeriodInput {
        name: "Quarterly".into(),
        evaluation_start: NaiveDate::from_ymd_opt(2027, 1, 1).unwrap(),
        evaluation_end: start - Days::new(1),
        config,
    };
    assert!(validate_period(&period).is_empty());
    let submissions = [
        (ReviewerRole::Manager, 80),
        (ReviewerRole::Peer, 60),
        (ReviewerRole::Peer, 75),
        (ReviewerRole::Peer, 90),
        (ReviewerRole::Evaluator, 90),
    ]
    .map(|(role, score)| (role, Decimal::from(score)));
    let PeriodScore::Complete { total, band } =
        combined_score(&period.config, &submissions, &[Decimal::ONE_HUNDRED])
    else {
        panic!("expected combined score");
    };
    assert_eq!(total, Decimal::new(8460, 2));
    assert_eq!(band.label, "3");
    assert!(matches!(
        combined_score(&period.config, &submissions, &[]),
        PeriodScore::Incomplete
    ));
    assert!(matches!(
        combined_score(&period.config, &submissions[..4], &[Decimal::ONE_HUNDRED]),
        PeriodScore::Incomplete
    ));
    let repeat = PeriodRepeat {
        months: 3,
        interval_days: 0,
        name_template: "Q{start_quarter} {start_year}".into(),
        lead_days: 1,
    };
    let next = repeat.occurrence(&period, 1).unwrap();
    assert_eq!(
        next.period.config.role_settings.unwrap()[0].opens_on,
        NaiveDate::from_ymd_opt(2027, 7, 1).unwrap()
    );
    assert_eq!(
        next.generate_on,
        NaiveDate::from_ymd_opt(2027, 6, 30).unwrap()
    );
    period.config.role_settings.as_mut().unwrap()[1].goal_mode = GoalMode::Score;
    assert!(
        validate_period(&period)
            .iter()
            .any(|issue| issue.message.contains("Only one role"))
    );
}

#[sqlx::test(migrations = "./migrations")]
async fn ordered_reviews_release_only_to_the_reviewee(pool: PgPool) {
    use employee_performance::{
        application::review_reviewer_setup::{
            ReviewReviewerSetupRepository, ReviewerPick, assign_reviewers,
        },
        domain::review_cycles::PeerNominationWindow,
    };
    use rust_decimal::Decimal;

    use employee_performance::{
        application::{
            invitations::{VerifiedIdentity, accept_invitation},
            provisioning::{ProvisionCompany, provision_company},
        },
        infrastructure::{PostgresInvitations, PostgresProvisioning},
    };
    let provisioned = provision_company(
        &PostgresProvisioning::new(pool.clone()),
        &ProvisionCompany {
            display_name: "Local".into(),
            legal_name: "Local".into(),
            code: "local".into(),
            admin_email: "admin@example.test".into(),
        },
    )
    .await
    .unwrap();
    let company = provisioned.company_id;
    let accepted = accept_invitation(
        &PostgresInvitations::new(pool.clone()),
        &provisioned.invitation_token,
        &VerifiedIdentity {
            issuer: "https://fixture.example.test".into(),
            subject: "first-admin".into(),
            email: "admin@example.test".into(),
        },
    )
    .await
    .unwrap()
    .unwrap();
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code,time_zone) VALUES($1,'Other','Other','other','UTC')")
        .bind(foreign).execute(&pool).await.unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let reviewer_setup = PostgresReviewReviewerSetup::new(pool.clone());
    let drafts = PostgresReviewCycles::new(pool.clone());
    let admin = require_company(&repo, accepted.user_id, company)
        .await
        .unwrap()
        .unwrap();
    let employee_actor = actor(&repo, &pool, company, "employee").await;
    let manager_actor = actor(&repo, &pool, company, "employee").await;
    let peer_actor = actor(&repo, &pool, company, "employee").await;
    let outsider = actor(&repo, &pool, foreign, "company_admin").await;
    let ids: Vec<Uuid> = (0..4).map(|_| Uuid::new_v4()).collect();
    let (employee, manager, peer, foreign_peer) = (ids[0], ids[1], ids[2], ids[3]);
    for (tenant, id, name) in [
        (company, employee, "Alice"),
        (company, manager, "Mara"),
        (company, peer, "Paulo"),
        (foreign, foreign_peer, "Paulo Abroad"),
    ] {
        sqlx::query(
            "INSERT INTO employees(id,company_id,company_employee_id,name) VALUES($1,$2,$3,$4)",
        )
        .bind(id)
        .bind(tenant)
        .bind(id.to_string())
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
    }
    for (account, id) in [
        (&employee_actor, employee),
        (&manager_actor, manager),
        (&peer_actor, peer),
    ] {
        sqlx::query("UPDATE company_memberships SET employee_id=$2 WHERE id=$1")
            .bind(account.membership_id)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
    }
    let today: NaiveDate = sqlx::query_scalar("SELECT (now() AT TIME ZONE 'UTC')::date")
        .fetch_one(&pool)
        .await
        .unwrap();
    let branch = Uuid::new_v4();
    sqlx::query("INSERT INTO branches(id,company_id,name,code,country_code) VALUES($1,$2,'Main','main','US')")
        .bind(branch).bind(company).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO work_assignments(id,company_id,employee_id,branch_id,manager_id,starts_on) VALUES($1,$2,$3,$4,$5,$6)")
        .bind(Uuid::new_v4()).bind(company).bind(employee).bind(branch).bind(manager).bind(today).execute(&pool).await.unwrap();
    let template = Uuid::new_v4();
    sqlx::query("INSERT INTO review_templates(id,company_id) VALUES($1,$2)")
        .bind(template)
        .bind(company)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO review_template_versions(company_id,template_id,version,definition,published_at) VALUES($1,$2,1,'{\"name\":\"Feedback\"}',now())")
        .bind(company).bind(template).execute(&pool).await.unwrap();
    let cycle = required(
        save_review_cycle(
            &drafts,
            &admin,
            None,
            ReviewCycleInput {
                name: "Annual".into(),
                defaults: CycleDefaults {
                    employees: vec![employee],
                },
            },
        )
        .await,
    );
    let review_opens = today + Days::new(4);
    let period = required(
        save_review_period(
            &drafts,
            &admin,
            cycle,
            None,
            ReviewPeriodInput {
                name: "First".into(),
                evaluation_start: today,
                evaluation_end: today,
                config: PeriodConfig {
                    peer_nomination: Some(PeerNominationWindow {
                        opens_on: today,
                        closes_on: today + Days::new(1),
                        approve_by: today + Days::new(2),
                        min_peers: 1,
                        max_peers: 2,
                    }),
                    role_settings: None,
                    goal_cycle_id: None,
                    final_legend: None,
                    employees: vec![employee],
                    roles: [ReviewerRole::Peer, ReviewerRole::Manager]
                        .into_iter()
                        .map(|role| RoleTemplate {
                            role,
                            template_id: template,
                            version: 1,
                        })
                        .collect(),
                    order: SubmissionOrder::Parallel,
                    stages: vec![Stage {
                        opens_on: review_opens,
                        due_on: review_opens,
                        roles: vec![ReviewerRole::Peer, ReviewerRole::Manager],
                    }],
                },
            },
        )
        .await,
    );

    let mut anchor = required(drafts.review_periods(&admin, cycle, 0).await)
        .remove(0)
        .data;
    let repeat = PeriodRepeat {
        months: 1,
        interval_days: 0,
        name_template: "{start_month} {start_year} Review".into(),
        lead_days: 1,
    };
    let next = repeat.occurrence(&anchor, 1).unwrap();
    let window = next.period.config.peer_nomination.unwrap();
    assert_eq!(window.opens_on, next.period.evaluation_end);
    assert_eq!(window.closes_on, window.opens_on + Days::new(1));
    assert_eq!(window.approve_by, window.opens_on + Days::new(2));
    assert_eq!(next.generate_on, window.opens_on - Days::new(1));
    anchor.config.peer_nomination.as_mut().unwrap().approve_by = review_opens + Days::new(1);
    assert!(
        validate_period(&anchor)
            .iter()
            .any(|issue| issue.field == "peer_nomination")
    );

    assert!(matches!(
        reviewer_setup.launch_preview(&outsider, period, 0).await,
        Err(TemplateError::NotFound)
    ));
    let initial = required(reviewer_setup.launch_preview(&admin, period, 0).await);
    assert!(initial.employees[0].roles[0].needs_reviewers);
    assert_eq!(
        initial.employees[0].roles[1].reviewers[0].reviewer_id,
        manager
    );
    assert_eq!(
        required(reviewer_setup.nomination_tasks(&employee_actor).await).len(),
        1
    );
    let candidates = required(
        reviewer_setup
            .nomination_candidates(&employee_actor, period, "paul".into())
            .await,
    );
    assert_eq!(candidates, vec![(peer, "Paulo".into())]);
    for invalid in [vec![], vec![employee], vec![peer, peer], vec![foreign_peer]] {
        assert!(matches!(
            reviewer_setup
                .submit_nominations(&employee_actor, period, invalid)
                .await,
            Err(TemplateError::Invalid(_))
        ));
    }
    assert!(matches!(
        reviewer_setup
            .submit_nominations(&peer_actor, period, vec![employee])
            .await,
        Err(TemplateError::Forbidden)
    ));
    required(
        reviewer_setup
            .submit_nominations(&employee_actor, period, vec![peer])
            .await,
    );
    assert!(required(reviewer_setup.pending_nominations(&peer_actor, 0).await).is_empty());
    let pending = required(reviewer_setup.pending_nominations(&manager_actor, 0).await);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].peer_id, peer);
    assert!(matches!(
        reviewer_setup
            .decide_nomination(&peer_actor, period, employee, peer, true)
            .await,
        Err(TemplateError::Forbidden)
    ));
    required(
        reviewer_setup
            .decide_nomination(&manager_actor, period, employee, peer, true)
            .await,
    );
    assert!(
        !required(reviewer_setup.launch_preview(&admin, period, 0).await).employees[0].roles[0]
            .needs_reviewers
    );
    assert!(matches!(
        reviewer_setup
            .submit_nominations(&employee_actor, period, vec![manager])
            .await,
        Err(TemplateError::Conflict)
    ));
    required(
        assign_reviewers(
            &reviewer_setup,
            &admin,
            period,
            employee,
            ReviewerRole::Manager,
            vec![ReviewerPick {
                id: peer,
                required: false,
            }],
        )
        .await,
    );
    let preview = required(reviewer_setup.launch_preview(&admin, period, 0).await);
    assert_eq!(preview.employees[0].roles[1].reviewers[0].reviewer_id, peer);
    assert!(preview.employees[0].roles[1].reviewers[0].required);
    let events: Vec<String> =
        sqlx::query_scalar("SELECT action FROM review_reviewer_events ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(events, ["nominated", "approved", "assigned"]);

    use employee_performance::{
        application::review_tasks::{ReviewTasksRepository, TaskChange, TaskCorrection, TaskWrite},
        domain::review_scoring::{Answer, Response},
        infrastructure::review_tasks::{PostgresReviewTasks, enqueue_due_review_notifications},
    };
    let review_tasks = PostgresReviewTasks::new(pool.clone());
    let question = Uuid::new_v4();
    let bands = serde_json::json!([
        {"minimum":"0","label":"Below expectations","description":"","color":"#2563EB"},
        {"minimum":"60","label":"Meets expectations","description":"","color":"#2563EB"}
    ]);
    let definition = serde_json::json!({
        "name":"Feedback","instructions":"","purpose":"evaluation","scoring_enabled":true,"show_numeric_score":true,"legend":bands.clone(),
        "categories":[{"id":Uuid::new_v4(),"name":"Feedback","weight":"100","indicators":[{
            "id":question,"name":"Feedback","prompt":"What did you observe?","guidance":"","question":{"type":"points","maximum":"100","increment":"1"},
            "required":true,"allow_not_observed":false,"require_comment":false,"scored":true,"weight":null
        }]}]
    });
    sqlx::query("UPDATE review_template_versions SET definition=$2 WHERE template_id=$1")
        .bind(template)
        .bind(definition)
        .execute(&pool)
        .await
        .unwrap();
    let row = required(drafts.review_periods(&admin, cycle, 0).await).remove(0);
    let mut draft = row.data;
    draft.config.final_legend = Some(serde_json::from_value(bands).unwrap());
    draft.config.peer_nomination = None;
    draft.config.order = SubmissionOrder::InOrder;
    draft.config.stages = [ReviewerRole::Manager, ReviewerRole::Peer]
        .into_iter()
        .map(|role| Stage {
            opens_on: today,
            due_on: today + Days::new(1),
            roles: vec![role],
        })
        .collect();
    use employee_performance::domain::review_cycles::{GoalMode, RoleSettings};
    let goal_cycle = Uuid::new_v4();
    sqlx::query("INSERT INTO goal_cycles(id,company_id,name,starts_on,ends_on) VALUES($1,$2,'Goal context',$3,$3)")
        .bind(goal_cycle).bind(company).bind(today).execute(&pool).await.unwrap();
    use employee_performance::{
        application::{
            goals::GoalWriteRepository,
            legacy_kpi_migration::{
                ImportClearedKpi, LegacyKpiScoring, assign_imported_cycle, import_cleared,
            },
        },
        domain::goals::Direction,
        infrastructure::{PostgresGoals, legacy_kpi_migration::PostgresLegacyKpiMigration},
    };
    let kpi = Uuid::new_v4();
    sqlx::query("INSERT INTO kpis(company_id,id,name,description,unit,default_target,starts_on,ends_on,submitted_at)
                 VALUES($1,$2,'Closed goal','','tickets',100,$3,$3,now())")
        .bind(company).bind(kpi).bind(today).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO kpi_branch_requests(company_id,kpi_id,branch_id,submitted_by,status,parallel)
                 VALUES($1,$2,$3,$4,'active',false)",
    )
    .bind(company)
    .bind(kpi)
    .bind(branch)
    .bind(admin.membership_id)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO kpi_assignments(company_id,kpi_id,employee_id,branch_id,submitted_target)
                 VALUES($1,$2,$3,$4,100)",
    )
    .bind(company)
    .bind(kpi)
    .bind(employee)
    .bind(branch)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO kpi_check_ins(company_id,kpi_id,employee_id,author_id,actual,effective_on,target_revision,target)
                 VALUES($1,$2,$3,$3,80.25,$4,1,100)")
        .bind(company).bind(kpi).bind(employee).bind(today).execute(&pool).await.unwrap();
    let imports = PostgresLegacyKpiMigration::new(pool.clone());
    let imported = import_cleared(
        &imports,
        &admin,
        ImportClearedKpi {
            kpi_id: kpi,
            employee_id: employee,
            confirm_new_goal: false,
            existing_goal_id: None,
            scoring: Some(LegacyKpiScoring {
                direction: Direction::Increase,
                baseline: rust_decimal::Decimal::ZERO,
            }),
        },
    )
    .await
    .unwrap();
    assign_imported_cycle(&imports, &admin, imported.goal_id, goal_cycle)
        .await
        .unwrap();
    PostgresGoals::new(pool.clone())
        .close(
            &admin,
            imported.goal_id,
            employee_performance::application::goals::GoalOutcome::Achieved,
            "Fixture".into(),
        )
        .await
        .unwrap();
    use employee_performance::{
        application::{
            goal_assignments::{save_draft, submit_draft},
            goal_reports::{GoalReportFilter, GoalReportOutput, GoalReportReader},
            goals::{GoalReadRepository, RecordProgress, record_approved_progress},
        },
        domain::{
            goal_assignments::{BulkGoalDraft, Recipient},
            goals::{GoalPeriod, MeasureValue, Measurement, NumericKind, ProgressUpdateMethod},
        },
        infrastructure::{
            goal_assignments::PostgresGoalAssignments, goal_reports::PostgresGoalReports,
        },
    };
    sqlx::query("INSERT INTO work_assignments(id,company_id,employee_id,branch_id,starts_on) VALUES($1,$2,$3,$4,$5)")
        .bind(Uuid::new_v4()).bind(company).bind(peer).bind(branch).bind(today)
        .execute(&pool).await.unwrap();
    let assignments = PostgresGoalAssignments::new(pool.clone());
    let assignment_draft = save_draft(
        &assignments,
        &admin,
        None,
        BulkGoalDraft {
            alignment: None,
            cycle_id: Some(goal_cycle),
            title: "Bulk Goal".into(),
            description: String::new(),
            period: GoalPeriod {
                start: today,
                end: today,
            },
            measurement: Measurement::Numeric {
                kind: NumericKind::Number,
                direction: Direction::Increase,
                update_method: ProgressUpdateMethod::SetCurrentValue,
                baseline: Decimal::ZERO,
                target: Decimal::from(100),
            },
            reviewer_id: None,
            recipients: [employee, peer]
                .into_iter()
                .map(|employee_id| Recipient {
                    employee_id,
                    target_override: None,
                    reviewer_override_id: None,
                    updater_ids: None,
                })
                .collect(),
        },
    )
    .await
    .unwrap();
    let branches = submit_draft(&assignments, &admin, assignment_draft)
        .await
        .unwrap();
    let assigned_ids = &branches[0].goal_ids;
    assert_eq!(assigned_ids.len(), 2);
    let goals = PostgresGoals::new(pool.clone());
    let rows = goals
        .editable_measurements(&employee_actor, None)
        .await
        .unwrap();
    let measurement = rows
        .iter()
        .find(|row| assigned_ids.contains(&row.goal_id))
        .unwrap();
    let assigned_goal = measurement.goal_id;
    record_approved_progress(
        &goals,
        &employee_actor,
        RecordProgress {
            goal_id: assigned_goal,
            key_result_id: measurement.result_id,
            expected_revision: measurement.revision,
            value: MeasureValue::Decimal(Decimal::from(90)),
            update_method: ProgressUpdateMethod::SetCurrentValue,
            effective_date: Some(today),
            note: String::new(),
        },
    )
    .await
    .unwrap();
    goals
        .close(
            &admin,
            assigned_goal,
            employee_performance::application::goals::GoalOutcome::Achieved,
            String::new(),
        )
        .await
        .unwrap();

    let report = PostgresGoalReports::new(pool.clone())
        .goal_report(
            &admin,
            &GoalReportFilter {
                cycle: Some(goal_cycle),
                ..Default::default()
            },
            GoalReportOutput::Page,
        )
        .await
        .unwrap();
    assert_eq!(report.total, 3);
    for id in assigned_ids {
        assert_eq!(report.rows.iter().filter(|row| row.id == *id).count(), 1);
    }
    assert_eq!(
        report
            .rows
            .iter()
            .find(|row| row.id == assigned_goal)
            .unwrap()
            .progress,
        Some(Decimal::from(90))
    );

    let mut goal_tx = pool.begin().await.unwrap();
    for (name, outcome) in [("Dropped goal", Some("dropped")), ("Open goal", None)] {
        let goal = Uuid::new_v4();
        sqlx::query("INSERT INTO goals(id,company_id,owner_id,creator_membership_id,goal_type,title,starts_on,ends_on,approved_version,cycle_id)
                     VALUES($1,$2,$3,$4,'individual',$5,$6,$6,1,$7)")
            .bind(goal).bind(company).bind(employee).bind(admin.membership_id).bind(name).bind(today).bind(goal_cycle)
            .execute(&mut *goal_tx).await.unwrap();
        sqlx::query("INSERT INTO goal_versions(company_id,goal_id,version,actor_membership_id,definition) VALUES($1,$2,1,$3,'{}')")
            .bind(company).bind(goal).bind(admin.membership_id).execute(&mut *goal_tx).await.unwrap();
        if let Some(outcome) = outcome {
            sqlx::query("INSERT INTO goal_closeouts(company_id,goal_id,actor_membership_id,outcome,note,snapshot)
                         VALUES($1,$2,$3,$4,'Fixture',jsonb_build_object('progress','80.25'::text))")
                .bind(company).bind(goal).bind(admin.membership_id).bind(outcome).execute(&mut *goal_tx).await.unwrap();
        }
    }
    goal_tx.commit().await.unwrap();
    draft.config.role_settings = Some(
        draft
            .config
            .stages
            .iter()
            .map(|stage| {
                let role = stage.roles[0];
                let manager = role == ReviewerRole::Manager;
                RoleSettings {
                    role,
                    opens_on: stage.opens_on,
                    due_on: stage.due_on,
                    goal_mode: if manager {
                        GoalMode::Score
                    } else {
                        GoalMode::Off
                    },
                    goal_cycle_id: manager.then_some(goal_cycle),
                    goal_weight: manager.then_some(Decimal::from(40)),
                    role_weight: manager.then_some(Decimal::from(100)),
                }
            })
            .collect(),
    );
    required(save_review_period(&drafts, &admin, cycle, Some((period, row.revision)), draft).await);

    // The reviewee can be reviewed by other people before receiving a login.
    sqlx::query("UPDATE company_memberships SET employee_id=NULL WHERE id=$1")
        .bind(employee_actor.membership_id)
        .execute(&pool)
        .await
        .unwrap();
    let without_login = required(reviewer_setup.launch_preview(&admin, period, 0).await);
    let manager_preview = without_login.employees[0]
        .roles
        .iter()
        .find(|row| row.role == "manager")
        .unwrap();
    assert_eq!(
        (
            manager_preview.goals_eligible,
            manager_preview.goals_needing_closeout,
            manager_preview.goals_excluded
        ),
        (Some(2), Some(1), Some(1))
    );
    assert!(without_login.employees[0].active);
    assert!(!without_login.employees[0].available);
    let (first, retry) = tokio::join!(
        review_tasks.launch(&admin, period, false),
        review_tasks.launch(&admin, period, false)
    );
    required(first);
    required(retry);
    assert!(matches!(
        review_tasks.launch(&outsider, period, false).await,
        Err(TemplateError::NotFound)
    ));
    sqlx::query("UPDATE company_memberships SET employee_id=$2 WHERE id=$1")
        .bind(employee_actor.membership_id)
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    let tasks = required(review_tasks.my_reviews(&peer_actor, 0).await);
    assert_eq!(tasks.len(), 2);
    let manager_task = tasks.iter().find(|task| task.role == "manager").unwrap();
    let peer_task = tasks.iter().find(|task| task.role == "peer").unwrap();
    assert_eq!(manager_task.availability, "available");
    assert_eq!(peer_task.availability, "blocked");
    assert!(matches!(
        review_tasks.task(&peer_actor, peer_task.id).await,
        Err(TemplateError::Forbidden)
    ));
    assert!(matches!(
        review_tasks.task(&employee_actor, manager_task.id).await,
        Err(TemplateError::NotFound)
    ));
    assert!(matches!(
        review_tasks
            .write_task(
                &peer_actor,
                manager_task.id,
                TaskWrite {
                    revision: manager_task.revision,
                    answers: vec![],
                    submit: true,
                }
            )
            .await,
        Err(TemplateError::Invalid(_))
    ));

    let response = Response {
        indicator_id: question,
        answer: Answer::Points(Decimal::from(60)),
        comment: String::new(),
        evidence_link: None,
    };
    required(
        review_tasks
            .write_task(
                &peer_actor,
                manager_task.id,
                TaskWrite {
                    revision: manager_task.revision,
                    answers: vec![response.clone()],
                    submit: false,
                },
            )
            .await,
    );
    let saved = required(review_tasks.task(&peer_actor, manager_task.id).await);
    assert_eq!(saved.answers.len(), 1);
    required(
        review_tasks
            .correct_task(
                &admin,
                manager_task.id,
                TaskCorrection {
                    revision: saved.summary.revision,
                    reason: "Restore the direct manager".into(),
                    change: TaskChange::Reassign(manager),
                },
            )
            .await,
    );
    assert!(matches!(
        review_tasks.task(&peer_actor, manager_task.id).await,
        Err(TemplateError::NotFound)
    ));
    use employee_performance::application::review_releases::{
        ResultScore, ReviewReleasesRepository,
    };
    let releases = PostgresReviewReleases::new(pool.clone());
    assert!(required(releases.my_results(&employee_actor, 0).await).is_empty());
    assert!(matches!(
        releases.my_result(&employee_actor, period).await,
        Err(TemplateError::NotFound)
    ));
    assert!(matches!(
        releases.release_result(&admin, period, employee).await,
        Err(TemplateError::Invalid(_))
    ));
    let snapshots: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT title,outcome,trim_scale(progress)::text FROM review_goal_snapshots
         WHERE company_id=$1 AND period_id=$2 AND role='manager' ORDER BY title",
    )
    .bind(company)
    .bind(period)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        snapshots,
        vec![
            (
                "Bulk Goal".into(),
                Some("achieved".into()),
                Some("90".into())
            ),
            (
                "Closed goal".into(),
                Some("achieved".into()),
                Some("80.25".into())
            ),
            (
                "Dropped goal".into(),
                Some("dropped".into()),
                Some("80.25".into())
            ),
            ("Open goal".into(), None, None),
        ]
    );
    let imported_snapshots: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM review_goal_snapshots WHERE company_id=$1 AND period_id=$2 AND goal_id=$3"
    ).bind(company).bind(period).bind(imported.goal_id).fetch_one(&pool).await.unwrap();
    assert_eq!(imported_snapshots, 1);
    let bulk_snapshots: Vec<Uuid> = sqlx::query_scalar(
        "SELECT goal_id FROM review_goal_snapshots WHERE company_id=$1 AND period_id=$2 AND goal_id=ANY($3)"
    ).bind(company).bind(period).bind(assigned_ids).fetch_all(&pool).await.unwrap();
    assert_eq!(bulk_snapshots, vec![assigned_goal]);

    let replacement_id = required(review_tasks.my_reviews(&manager_actor, 0).await)[0].id;
    let replacement = required(review_tasks.task(&manager_actor, replacement_id).await);
    assert!(replacement.answers.is_empty());
    required(
        review_tasks
            .write_task(
                &manager_actor,
                replacement_id,
                TaskWrite {
                    revision: replacement.summary.revision,
                    answers: vec![response],
                    submit: true,
                },
            )
            .await,
    );
    let submitted_detail = required(review_tasks.task(&manager_actor, replacement_id).await);
    assert!(matches!(
        submitted_detail.submitted_score,
        Some(employee_performance::domain::review_scoring::Score::Complete { total, .. }) if total == Decimal::from(60)
    ));
    assert_eq!(
        required(review_tasks.task(&peer_actor, peer_task.id).await)
            .summary
            .availability,
        "available"
    );

    assert!(submitted_detail.summary.can_reopen);
    let revision = submitted_detail.summary.revision;
    assert!(matches!(
        review_tasks
            .correct_task(
                &manager_actor,
                replacement_id,
                TaskCorrection {
                    revision,
                    reason: "Attempt without admin access".into(),
                    change: TaskChange::Reopen(None),
                }
            )
            .await,
        Err(TemplateError::Forbidden)
    ));
    required(
        review_tasks
            .correct_task(
                &admin,
                replacement_id,
                TaskCorrection {
                    revision,
                    reason: "Review needs a clarification".into(),
                    change: TaskChange::Reopen(Some(today + Days::new(3))),
                },
            )
            .await,
    );
    let reopened = required(review_tasks.task(&manager_actor, replacement_id).await);
    assert_eq!(reopened.summary.due_on, today + Days::new(3));
    assert_eq!(reopened.summary.availability, "available");
    assert!(reopened.submitted_score.is_none());
    assert_eq!(reopened.answers.len(), 1);
    assert!(
        required(review_tasks.my_reviews(&peer_actor, 0).await)
            .iter()
            .any(|task| task.id == peer_task.id && task.availability == "blocked")
    );
    required(
        review_tasks
            .write_task(
                &manager_actor,
                replacement_id,
                TaskWrite {
                    revision: reopened.summary.revision,
                    answers: reopened.answers,
                    submit: true,
                },
            )
            .await,
    );
    required(
        review_tasks
            .correct_task(
                &admin,
                peer_task.id,
                TaskCorrection {
                    revision: peer_task.revision,
                    reason: "Reviewer unavailable".into(),
                    change: TaskChange::Waive,
                },
            )
            .await,
    );
    assert!(matches!(
        review_tasks
            .write_task(
                &peer_actor,
                peer_task.id,
                TaskWrite {
                    revision: peer_task.revision,
                    answers: vec![],
                    submit: false,
                }
            )
            .await,
        Err(TemplateError::Conflict)
    ));
    required(enqueue_due_review_notifications(&pool).await);
    required(enqueue_due_review_notifications(&pool).await);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM review_task_notifications")
            .fetch_one(&pool)
            .await
            .unwrap(),
        3
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM review_submissions")
            .fetch_one(&pool)
            .await
            .unwrap(),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM review_task_activity")
            .fetch_one(&pool)
            .await
            .unwrap(),
        3
    );
    let preview = required(releases.result_preview(&admin, period, employee).await);
    assert_eq!(preview.required_remaining, 0);
    assert_eq!(preview.submitted, 1);
    assert!(preview.snapshot.feedback.is_empty());
    assert!(matches!(
        releases.result_preview(&outsider, period, employee).await,
        Err(TemplateError::NotFound)
    ));
    let (release, retry) = tokio::join!(
        releases.release_result(&admin, period, employee),
        releases.release_result(&admin, period, employee),
    );
    required(release);
    required(retry);
    let released_task = required(review_tasks.task(&manager_actor, replacement_id).await);
    assert!(!released_task.summary.can_reopen);
    assert!(matches!(
        review_tasks
            .correct_task(
                &admin,
                replacement_id,
                TaskCorrection {
                    revision: released_task.summary.revision,
                    reason: "Too late".into(),
                    change: TaskChange::Reopen(None),
                }
            )
            .await,
        Err(TemplateError::Invalid(_))
    ));
    assert!(matches!(
        releases.my_result(&peer_actor, period).await,
        Err(TemplateError::NotFound)
    ));
    assert_eq!(
        required(releases.my_results(&employee_actor, 0).await).len(),
        1
    );
    let result = required(releases.my_result(&employee_actor, period).await);
    assert!(matches!(
        result.snapshot.score,
        ResultScore::Complete { total, ref band }
            if total == Decimal::new(7005, 2) && band.label == "Meets expectations"
    ));
    let manager_score = result
        .snapshot
        .roles
        .iter()
        .find(|row| row.role == ReviewerRole::Manager)
        .unwrap();
    assert_eq!(manager_score.questionnaire_average, Some(Decimal::from(60)));
    assert_eq!(manager_score.goal_average, Some(Decimal::new(85125, 3)));
    assert_eq!(manager_score.goal_weight, Some(Decimal::from(40)));
    assert_eq!(result.snapshot.feedback.len(), 1);
    assert_eq!(result.snapshot.feedback[0].assignment_id, replacement_id);
    assert!(
        matches!(&result.snapshot.feedback[0].answers[0].answer, Answer::Points(points) if *points == Decimal::from(60))
    );
    sqlx::query("UPDATE review_periods SET name='Renamed review' WHERE id=$1")
        .bind(period)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        required(releases.my_result(&employee_actor, period).await)
            .snapshot
            .period,
        "First"
    );
    // The same company admin loses management access to this result if linked to the reviewee.
    sqlx::query("UPDATE company_memberships SET employee_id=NULL WHERE id=$1")
        .bind(employee_actor.membership_id)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE company_memberships SET employee_id=$2 WHERE id=$1")
        .bind(admin.membership_id)
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET active=false WHERE company_id=$1 AND id=$2")
        .bind(company)
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        releases.result_preview(&admin, period, employee).await,
        Err(TemplateError::Forbidden)
    ));
}
