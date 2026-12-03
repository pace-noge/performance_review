use employee_performance::application::access::require_company;
use employee_performance::infrastructure::{
    PostgresInvitations, PostgresProvisioning, access::PostgresAccess,
};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = "./migrations")]
async fn active_membership_is_required_for_each_company(pool: PgPool) {
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let user = Uuid::new_v4();
    let membership = Uuid::new_v4();
    sqlx::query("INSERT INTO companies (id, display_name, legal_name, code) VALUES ($1, 'A', 'A', 'a'), ($2, 'B', 'B', 'b')")
        .bind(a).bind(b).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO users (id, issuer, subject) VALUES ($1, 'test', 'user')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO company_memberships (id, company_id, user_id) VALUES ($1, $2, $3)")
        .bind(membership)
        .bind(a)
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let branch = Uuid::new_v4();
    sqlx::query("INSERT INTO branches (id, company_id, name) VALUES ($1, $2, 'Jakarta')")
        .bind(branch)
        .bind(a)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO access_grants (id, company_id, membership_id, role, branch_id) VALUES ($1, $2, $3, 'branch_admin', $4)")
        .bind(Uuid::new_v4()).bind(a).bind(membership).bind(branch).execute(&pool).await.unwrap();
    let repo = PostgresAccess::new(pool.clone());
    let context = require_company(&repo, user, a).await.unwrap().unwrap();
    assert!(context.policy.can_manage_branch(branch));
    assert!(!context.policy.can_manage_branch(Uuid::new_v4()));
    assert!(!context.policy.can_manage_company());
    assert_eq!(
        require_company(&repo, user, a)
            .await
            .unwrap()
            .unwrap()
            .membership_id,
        membership
    );
    assert!(require_company(&repo, user, b).await.unwrap().is_none());
    sqlx::query("UPDATE company_memberships SET active = false WHERE id = $1")
        .bind(membership)
        .execute(&pool)
        .await
        .unwrap();
    assert!(require_company(&repo, user, a).await.unwrap().is_none());
}

#[sqlx::test(migrations = "./migrations")]
async fn provisioning_creates_company_and_admin_invitation_atomically(pool: PgPool) {
    use employee_performance::application::provisioning::{ProvisionCompany, provision_company};
    use sha2::{Digest, Sha256};

    let repo = PostgresProvisioning::new(pool.clone());
    let command = ProvisionCompany {
        display_name: "Example".into(),
        legal_name: "Example Ltd".into(),
        code: "example".into(),
        admin_email: "admin@example.org".into(),
    };
    let result = provision_company(&repo, &command).await.unwrap();
    let stored_hash = sqlx::query_scalar::<_, Vec<u8>>(
        "SELECT token_hash FROM company_invitations
         WHERE company_id = $1 AND email = 'admin@example.org' AND role = 'company_admin'
           AND expires_at > now() AND accepted_at IS NULL",
    )
    .bind(result.company_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored_hash,
        Sha256::digest(result.invitation_token).to_vec()
    );
    assert!(provision_company(&repo, &command).await.is_err());
    let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM company_invitations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);

    let invalid = ProvisionCompany {
        code: "rollback".into(),
        admin_email: " ".into(),
        ..command
    };
    assert!(provision_company(&repo, &invalid).await.is_err());
    let orphan = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM companies WHERE code = 'rollback')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!orphan);
}

#[sqlx::test(migrations = "./migrations")]
async fn admin_invitation_requires_matching_identity_and_is_single_use(pool: PgPool) {
    use employee_performance::application::{
        invitations::{VerifiedIdentity, accept_invitation},
        provisioning::{ProvisionCompany, provision_company},
    };

    let invitations = PostgresInvitations::new(pool.clone());
    let provisioning = PostgresProvisioning::new(pool.clone());
    let repo = PostgresAccess::new(pool);
    let company = provision_company(
        &provisioning,
        &ProvisionCompany {
            display_name: "Example".into(),
            legal_name: "Example Ltd".into(),
            code: "example".into(),
            admin_email: "admin@example.org".into(),
        },
    )
    .await
    .unwrap();

    let wrong = VerifiedIdentity {
        issuer: "https://identity.example.org".into(),
        subject: "wrong".into(),
        email: "someone@example.org".into(),
    };
    assert!(
        accept_invitation(&invitations, &company.invitation_token, &wrong)
            .await
            .unwrap()
            .is_none()
    );

    let admin = VerifiedIdentity {
        issuer: wrong.issuer,
        subject: "admin".into(),
        email: "Admin@example.org".into(),
    };
    let (first, second) = tokio::join!(
        accept_invitation(&invitations, &company.invitation_token, &admin),
        accept_invitation(&invitations, &company.invitation_token, &admin)
    );
    let accepted: Vec<_> = [first.unwrap(), second.unwrap()]
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(accepted.len(), 1);
    let context = require_company(&repo, accepted[0].user_id, company.company_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(context.membership_id, accepted[0].membership_id);
    assert!(context.policy.can_manage_company());
}

#[sqlx::test(migrations = "./migrations")]
async fn company_picker_lists_only_active_companies_and_memberships(pool: PgPool) {
    use employee_performance::application::access::list_companies;

    let user = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, issuer, subject) VALUES ($1, 'test', 'picker')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let expected = Uuid::new_v4();
    for (id, name, active, membership) in [
        (expected, "Visible", true, Some(true)),
        (Uuid::new_v4(), "Inactive company", false, Some(true)),
        (Uuid::new_v4(), "Revoked membership", true, Some(false)),
        (Uuid::new_v4(), "Other tenant", true, None),
    ] {
        sqlx::query("INSERT INTO companies (id, display_name, legal_name, code, active) VALUES ($1, $2, $2, $2, $3)")
            .bind(id).bind(name).bind(active).execute(&pool).await.unwrap();
        if let Some(active) = membership {
            sqlx::query("INSERT INTO company_memberships (id, company_id, user_id, active) VALUES ($1, $2, $3, $4)")
                .bind(Uuid::new_v4()).bind(id).bind(user).bind(active).execute(&pool).await.unwrap();
        }
    }

    let companies = list_companies(&PostgresAccess::new(pool), user)
        .await
        .unwrap();
    assert_eq!(companies.len(), 1);
    assert_eq!(companies[0].company_id, expected);
    assert_eq!(companies[0].display_name, "Visible");
}
