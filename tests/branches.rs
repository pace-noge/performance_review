use employee_performance::{
    application::{
        access::require_company,
        branches::{BranchChanges, BranchError, create_branch, list_branches, update_branch},
    },
    infrastructure::{PostgresBranches, access::PostgresAccess},
};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = "./migrations")]
async fn branch_writes_require_company_admin_and_stay_inside_company(pool: PgPool) {
    let user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, issuer, subject) VALUES ($1, 'test', 'branches')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let mut memberships = Vec::new();
    for (company, code) in [(a, "a"), (b, "b")] {
        sqlx::query(
            "INSERT INTO companies (id, display_name, legal_name, code) VALUES ($1, $2, $2, $2)",
        )
        .bind(company)
        .bind(code)
        .execute(&pool)
        .await
        .unwrap();
        let membership = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO company_memberships (id, company_id, user_id) VALUES ($1, $2, $3)",
        )
        .bind(membership)
        .bind(company)
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
        memberships.push(membership);
    }
    sqlx::query("INSERT INTO access_grants (id, company_id, membership_id, role) VALUES ($1, $2, $3, 'company_admin')")
        .bind(Uuid::new_v4()).bind(a).bind(memberships[0]).execute(&pool).await.unwrap();
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO branches (id, company_id, name) VALUES ($1, $2, 'Foreign')")
        .bind(foreign)
        .bind(b)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO access_grants (id, company_id, membership_id, role, branch_id) VALUES ($1, $2, $3, 'branch_admin', $4)")
        .bind(Uuid::new_v4()).bind(b).bind(memberships[1]).bind(foreign).execute(&pool).await.unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let branches = PostgresBranches::new(pool.clone());
    let admin = require_company(&repo, user, a).await.unwrap().unwrap();
    let branch_admin = require_company(&repo, user, b).await.unwrap().unwrap();
    let changes = |name: &str, active| BranchChanges {
        name: name.into(),
        active,
        code: "001".into(),
        country_code: "ID".into(),
        parent_id: None,
        address: Some("Jl. Merdeka – อาคาร 2".into()),
        locality: Some("Jakarta".into()),
        region: Some("DKI Jakarta".into()),
        postal_code: Some("01234".into()),
        phone_number: Some("+62 21 555 0100".into()),
    };
    assert!(matches!(
        create_branch(&branches, &branch_admin, changes("Denied", true)).await,
        Err(BranchError::Forbidden)
    ));
    assert!(matches!(
        list_branches(&branches, &branch_admin).await,
        Err(BranchError::Forbidden)
    ));
    assert!(matches!(
        create_branch(&branches, &admin, changes(" ", true)).await,
        Err(BranchError::InvalidName)
    ));
    assert!(matches!(
        update_branch(&branches, &admin, foreign, changes("Denied", true)).await,
        Err(BranchError::NotFound)
    ));
    let branch = create_branch(&branches, &admin, changes(" Jakarta ", true))
        .await
        .unwrap();
    assert_eq!(branch.name, "Jakarta");
    assert_eq!(branch.code.as_deref(), Some("001"));
    assert_eq!(branch.country_code.as_deref(), Some("ID"));
    assert_eq!(branch.address.as_deref(), Some("Jl. Merdeka – อาคาร 2"));
    assert_eq!(branch.postal_code.as_deref(), Some("01234"));
    assert_eq!(branch.phone_number.as_deref(), Some("+62 21 555 0100"));
    let updated = update_branch(
        &branches,
        &admin,
        branch.id,
        changes("Jakarta Central", false),
    )
    .await
    .unwrap();
    assert!(!updated.active);
    let rows = list_branches(&branches, &admin).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Jakarta Central");

    let mut invalid = changes("Invalid", true);
    invalid.country_code = "ZZ".into();
    assert!(matches!(
        create_branch(&branches, &admin, invalid).await,
        Err(BranchError::InvalidDetails)
    ));

    let mut parent = changes("Regional HQ", true);
    parent.code = "HQ".into();
    parent.country_code = "SG".into();
    let mut duplicate = changes("Duplicate", true);
    duplicate.code = " hq ".into();
    let (first, second) = tokio::join!(
        create_branch(&branches, &admin, parent),
        create_branch(&branches, &admin, duplicate),
    );
    let root = match (first, second) {
        (Ok(root), Err(BranchError::DuplicateCode))
        | (Err(BranchError::DuplicateCode), Ok(root)) => root,
        _ => panic!("exactly one case-insensitive code must be accepted"),
    };
    let root_changes = |parent_id| {
        let mut draft = changes(&root.name, true);
        draft.code = root.code.clone().unwrap();
        draft.country_code = "SG".into();
        draft.parent_id = parent_id;
        draft
    };

    assert!(matches!(
        update_branch(&branches, &admin, root.id, root_changes(Some(foreign))).await,
        Err(BranchError::InvalidParent)
    ));
    assert!(matches!(
        update_branch(&branches, &admin, root.id, root_changes(Some(root.id))).await,
        Err(BranchError::InvalidParent)
    ));

    let mut child = changes("Jakarta Central", false);
    child.parent_id = Some(root.id);
    let moved = update_branch(&branches, &admin, branch.id, child)
        .await
        .unwrap();
    assert_eq!(moved.parent_id, Some(root.id));
    assert!(matches!(
        update_branch(&branches, &admin, root.id, root_changes(Some(branch.id))).await,
        Err(BranchError::InvalidParent)
    ));
    update_branch(
        &branches,
        &admin,
        branch.id,
        changes("Jakarta Central", false),
    )
    .await
    .unwrap();
    let mut child = changes("Jakarta Central", false);
    child.parent_id = Some(root.id);
    let (a_move, b_move) = tokio::join!(
        update_branch(&branches, &admin, branch.id, child),
        update_branch(&branches, &admin, root.id, root_changes(Some(branch.id))),
    );
    assert!(matches!(
        (a_move, b_move),
        (Ok(_), Err(BranchError::InvalidParent)) | (Err(BranchError::InvalidParent), Ok(_))
    ));

    sqlx::query("INSERT INTO access_grants (id, company_id, membership_id, role) VALUES ($1, $2, $3, 'company_admin')")
        .bind(Uuid::new_v4()).bind(b).bind(memberships[1]).execute(&pool).await.unwrap();
    let second_admin = require_company(&repo, user, b).await.unwrap().unwrap();
    let before = list_branches(&branches, &second_admin)
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(before.id, foreign);
    assert_eq!(before.code, None);
    assert_eq!(before.country_code, None);
    let edited = update_branch(&branches, &second_admin, foreign, root_changes(None))
        .await
        .unwrap();
    assert_eq!(edited.id, foreign);
    assert_eq!(edited.code, root.code);
}
