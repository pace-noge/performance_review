use chrono::NaiveDate;
use employee_performance::{
    application::{
        access::{CompanyContext, require_company},
        employees::{
            AssignmentChanges, EmployeeChanges, replace_assignment, save_employee, workforce,
        },
        organization::{Change, OrganizationError, read_directory, save_record},
        settings::{Selector, Stage, set_policy, settings},
        users::{MemberChanges, members, update_member},
    },
    domain::access::{AccessGrant, AccessPolicy},
    infrastructure::{
        PostgresEmployees, PostgresMemberships, PostgresOrganization, PostgresSettings,
        access::PostgresAccess,
    },
};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = "./migrations")]
async fn company_rules_preserve_history_and_scope(pool: PgPool) {
    let company = Uuid::new_v4();
    let other = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'A','A','a'),($2,'B','B','b')")
        .bind(company).bind(other).execute(&pool).await.unwrap();
    let user = Uuid::new_v4();
    let member = Uuid::new_v4();
    sqlx::query("INSERT INTO users(id,issuer,subject) VALUES($1,'test','admin')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO company_memberships(id,company_id,user_id) VALUES($1,$2,$3)")
        .bind(member)
        .bind(company)
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,'company_admin')")
        .bind(Uuid::new_v4()).bind(company).bind(member).execute(&pool).await.unwrap();
    let jakarta = Uuid::new_v4();
    let surabaya = Uuid::new_v4();
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO branches(id,company_id,name) VALUES($1,$4,'Jakarta'),($2,$4,'Surabaya'),($3,$5,'Foreign')")
        .bind(jakarta).bind(surabaya).bind(foreign).bind(company).bind(other).execute(&pool).await.unwrap();
    let employees = PostgresEmployees::new(pool.clone());
    let organization = PostgresOrganization::new(pool.clone());
    let company_settings = PostgresSettings::new(pool.clone());
    let memberships = PostgresMemberships::new(pool.clone());
    let repo = PostgresAccess::new(pool);
    let actor = require_company(&repo, user, company)
        .await
        .unwrap()
        .unwrap();
    let root = save_record(
        &organization,
        &actor,
        Change::Unit {
            id: None,
            name: "Operations".into(),
            parent_id: None,
        },
    )
    .await
    .unwrap();
    let child = save_record(
        &organization,
        &actor,
        Change::Unit {
            id: None,
            name: "Support".into(),
            parent_id: Some(root),
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        save_record(
            &organization,
            &actor,
            Change::Unit {
                id: Some(root),
                name: "Operations".into(),
                parent_id: Some(child)
            }
        )
        .await,
        Err(OrganizationError::Invalid)
    ));
    let job = save_record(
        &organization,
        &actor,
        Change::Job {
            id: None,
            name: "Support lead".into(),
        },
    )
    .await
    .unwrap();
    let position = save_record(
        &organization,
        &actor,
        Change::Position {
            id: None,
            name: "Jakarta support lead".into(),
            branch_id: jakarta,
            unit_id: child,
            job_id: job,
            active: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        read_directory(&organization, &actor)
            .await
            .unwrap()
            .positions
            .len(),
        1
    );
    let employee = save_employee(
        &employees,
        &actor,
        EmployeeChanges {
            id: None,
            name: "Employee".into(),
            company_employee_id: "00042".into(),
            active: true,
        },
    )
    .await
    .unwrap();
    let starts = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
    let transfer = NaiveDate::from_ymd_opt(2025, 6, 1).unwrap();
    let assignment = |branch_id, position_id, starts_on| AssignmentChanges {
        branch_id,
        position_id,
        starts_on,
        ends_on: None,
        manager_id: None,
    };
    replace_assignment(
        &employees,
        &actor,
        employee,
        assignment(jakarta, Some(position), starts),
    )
    .await
    .unwrap();
    assert!(
        replace_assignment(
            &employees,
            &actor,
            employee,
            assignment(surabaya, Some(position), transfer)
        )
        .await
        .is_err()
    );
    let history = workforce(&employees, &actor).await;
    assert_eq!(history.unwrap().assignments[0].ends_on, None);
    let (a, b) = tokio::join!(
        replace_assignment(
            &employees,
            &actor,
            employee,
            assignment(surabaya, None, transfer)
        ),
        replace_assignment(
            &employees,
            &actor,
            employee,
            assignment(surabaya, None, transfer)
        )
    );
    assert_eq!(usize::from(a.is_ok()) + usize::from(b.is_ok()), 1);
    let history = workforce(&employees, &actor).await.unwrap();
    assert_eq!(history.employees[0].company_employee_id, "00042");
    assert_eq!(history.assignments.len(), 2);
    assert_eq!(history.assignments[1].ends_on, Some(transfer));

    let branch_actor = |branch| CompanyContext {
        membership_id: member,
        company_id: company,
        user_id: user,
        policy: AccessPolicy::new(vec![AccessGrant::BranchAdmin(branch)]),
    };
    let jakarta_admin = branch_actor(jakarta);
    let surabaya_admin = branch_actor(surabaya);
    assert!(
        workforce(&employees, &jakarta_admin)
            .await
            .unwrap()
            .employees
            .is_empty()
    );
    let visible = workforce(&employees, &surabaya_admin).await.unwrap();
    assert_eq!(visible.employees[0].id, employee);
    assert_eq!(visible.assignments.len(), 1);
    assert!(
        read_directory(&organization, &surabaya_admin)
            .await
            .unwrap()
            .positions
            .is_empty()
    );
    assert!(matches!(
        save_record(
            &organization,
            &surabaya_admin,
            Change::Job {
                id: None,
                name: "Denied".into()
            }
        )
        .await,
        Err(OrganizationError::Forbidden),
    ));

    let stages = || {
        vec![Stage {
            all_required: true,
            selectors: vec![Selector::Employee(employee)],
        }]
    };
    set_policy(&company_settings, &actor, None, Some(true), stages())
        .await
        .unwrap();
    set_policy(
        &company_settings,
        &actor,
        Some(jakarta),
        Some(false),
        vec![],
    )
    .await
    .unwrap();
    assert!(
        set_policy(
            &company_settings,
            &actor,
            Some(foreign),
            Some(true),
            stages()
        )
        .await
        .is_err()
    );
    assert_eq!(
        settings(&company_settings, &actor)
            .await
            .unwrap()
            .policies
            .len(),
        2
    );
    use employee_performance::application::settings::{Workflow, set_workflow_policy};
    set_workflow_policy(
        &company_settings,
        &actor,
        Workflow::GoalCreation,
        Some(jakarta),
        Some(true),
        vec![Stage {
            all_required: true,
            selectors: vec![Selector::GoalOwner],
        }],
    )
    .await
    .unwrap();
    set_workflow_policy(
        &company_settings,
        &actor,
        Workflow::GoalCreation,
        Some(jakarta),
        Some(false),
        vec![],
    )
    .await
    .unwrap();
    let config = settings(&company_settings, &actor).await.unwrap();
    let goal_policy = config
        .policies
        .iter()
        .find(|p| p.workflow == Workflow::GoalCreation)
        .unwrap();
    assert!(!goal_policy.enabled);
    assert_eq!(goal_policy.stages.len(), 1);
    assert!(matches!(
        goal_policy.stages[0].selectors.as_slice(),
        [Selector::GoalOwner]
    ));
    assert!(
        !config
            .policies
            .iter()
            .any(|p| p.workflow == Workflow::GoalEdit)
    );
    assert!(
        config
            .policies
            .iter()
            .any(|p| p.workflow == Workflow::KpiCreation && p.branch_id.is_none() && p.enabled)
    );
    set_workflow_policy(
        &company_settings,
        &actor,
        Workflow::GoalCreation,
        Some(jakarta),
        None,
        vec![],
    )
    .await
    .unwrap();
    set_policy(&company_settings, &actor, Some(jakarta), None, vec![])
        .await
        .unwrap();
    assert_eq!(
        settings(&company_settings, &actor)
            .await
            .unwrap()
            .policies
            .len(),
        1
    );
    assert!(
        update_member(
            &memberships,
            &actor,
            MemberChanges {
                id: member,
                active: false,
                employee_id: Some(employee),
                company_admin: false,
                employee_access: true,
                branch_ids: vec![jakarta]
            }
        )
        .await
        .is_err()
    );
    update_member(
        &memberships,
        &actor,
        MemberChanges {
            id: member,
            active: true,
            employee_id: Some(employee),
            company_admin: true,
            employee_access: true,
            branch_ids: vec![jakarta],
        },
    )
    .await
    .unwrap();
    let rows = members(&memberships, &actor).await.unwrap();
    let updated = rows.iter().find(|row| row.id == member).unwrap();
    assert_eq!(updated.employee_id, Some(employee));
    assert!(updated.active && updated.company_admin && updated.employee_access);
    assert_eq!(updated.branch_ids, vec![jakarta]);
    assert!(
        require_company(&repo, user, company)
            .await
            .unwrap()
            .unwrap()
            .policy
            .can_manage_company()
    );
}
