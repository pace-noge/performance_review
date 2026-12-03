use employee_performance::{
    application::invitations::{
        VerifiedIdentity, accept_email_invitation, list_matching_invitations,
    },
    infrastructure::PostgresInvitations,
};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = "./migrations")]
async fn acceptance_binds_identity_and_is_race_safe(pool: PgPool) {
    let company_a = Uuid::new_v4();
    let company_b = Uuid::new_v4();
    let company_c = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO companies (id,display_name,legal_name,code)
         VALUES ($1,'Company A','Company A','a'),($2,'Company B','Company B','b'),($3,'Company C','Company C','c')",
    )
    .bind(company_a)
    .bind(company_b)
    .bind(company_c)
    .execute(&pool)
    .await
    .unwrap();

    let active = Uuid::new_v4();
    let other = Uuid::new_v4();
    let expired = Uuid::new_v4();
    let revoked = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO company_email_invitations
          (id,company_id,email,role,issuer,subject,expires_at,revoked_at)
         VALUES
          ($1,$5,'worker@example.org','employee','https://issuer.example','worker',now()+interval '1 hour',NULL),
          ($2,$6,'worker@example.org','company_admin','https://issuer.example','worker',now()+interval '1 hour',NULL),
          ($3,$7,'worker@example.org','company_admin','https://issuer.example','worker',now()-interval '1 hour',NULL),
          ($4,$5,'worker@example.org','company_admin','https://issuer.example','worker',now()+interval '1 hour',now())",
    )
    .bind(active).bind(other).bind(expired).bind(revoked).bind(company_a).bind(company_b).bind(company_c)
    .execute(&pool).await.unwrap();

    let repo = PostgresInvitations::new(pool.clone());
    let identity = |issuer: &str, subject: &str, email: &str| VerifiedIdentity {
        issuer: issuer.into(),
        subject: subject.into(),
        email: email.into(),
    };
    for wrong in [
        identity("https://other.example", "worker", "worker@example.org"),
        identity("https://issuer.example", "other", "worker@example.org"),
        identity("https://issuer.example", "worker", "other@example.org"),
    ] {
        assert!(
            list_matching_invitations(&repo, &wrong)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            accept_email_invitation(&repo, active, &wrong)
                .await
                .unwrap()
                .is_none()
        );
    }
    let verified = identity("https://issuer.example", "worker", "Worker@example.org");
    assert_eq!(
        list_matching_invitations(&repo, &verified)
            .await
            .unwrap()
            .len(),
        2
    );
    for id in [expired, revoked] {
        assert!(
            accept_email_invitation(&repo, id, &verified)
                .await
                .unwrap()
                .is_none()
        );
    }

    let (a, b) = tokio::join!(
        accept_email_invitation(&repo, active, &verified),
        accept_email_invitation(&repo, active, &verified),
    );
    let a = a.unwrap().unwrap();
    let b = b.unwrap().unwrap();
    assert_eq!(a.membership_id, b.membership_id);
    assert_eq!(a.company_id, company_a);
    let pending = list_matching_invitations(&repo, &verified).await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, other);
    let role =
        sqlx::query_scalar::<_, String>("SELECT role FROM access_grants WHERE membership_id=$1")
            .bind(a.membership_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(role, "employee");

    let second = accept_email_invitation(&repo, other, &verified)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.user_id, a.user_id);
    assert_eq!(second.company_id, company_b);
    assert_ne!(second.membership_id, a.membership_id);

    sqlx::query("UPDATE company_memberships SET active=false WHERE id=$1")
        .bind(a.membership_id)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        accept_email_invitation(&repo, active, &verified)
            .await
            .unwrap()
            .is_none()
    );
}
