# Developer guide

Start with the [local setup instructions](../README.md#run-locally). For a hosted environment, see [deployment](DEPLOYMENT.md) and the [fresh-install checklist](SETUP.md).

## Local services

| Service | Address | Purpose |
| --- | --- | --- |
| Vue app | `http://127.0.0.1:5173` | Browser entry point |
| Rust API | `http://127.0.0.1:3000` | API and OIDC callback |
| PostgreSQL | `127.0.0.1:55432` | Application and integration-test data |
| Keycloak | `http://127.0.0.1:8180` | Local `employee-performance` realm |
| Mailpit | `http://127.0.0.1:8025` | Local mailbox, with SMTP on port `1025` |

Vite proxies `/api` and `/auth` to the API. Set `DEV_API_TARGET` when using a different local API address. Keep the browser origin and `APP_UI_ORIGIN` consistent. The Keycloak issuer and redirect URI must match the realm and client configuration. For branded account setup and email invitations, follow the [onboarding configuration](HANDOFF.md#email-onboarding). The [environment template](../.env.example) lists the local settings.

## Architecture

| Path | Responsibility |
| --- | --- |
| [src/domain](../src/domain) | Business rules and value types such as role grants, goal periods, and measurement calculations |
| [src/application](../src/application) | Use cases, commands, and repository contracts |
| [src/infrastructure](../src/infrastructure) | PostgreSQL transactions, OIDC, email, and job queue adapters |
| [src/presentation/http](../src/presentation/http) | Axum routes, request and response DTOs, and OpenAPI annotations |
| [web/src/goals](../web/src/goals) | Goal list, editor, progress, and approval screens |
| [web/src/organization](../web/src/organization) | Administration and workforce screens |
| [migrations](../migrations) | Versioned PostgreSQL schema |
| [tests](../tests) | Domain, HTTP contract, and PostgreSQL integration tests |

HTTP handlers resolve the active company membership and translate DTOs into application commands. Use cases enforce business rules and call repository interfaces. SQL implementations keep state changes in the same transaction when they must succeed or fail together. The Vue app consumes generated API types.

## Goal and approval invariants

- Alignments stay within a company and point to a higher goal type. The parent period must contain the child period. A child can contribute directly to a parent or to one of its key results.
- PostgreSQL stores derived progress. Approved writes refresh the affected goal and its ancestors. Child progress can replace a parent measurement while preserving its manual value for when the last contributing child is removed.
- Progress requests carry expected measurement revisions. Edit requests carry the expected approved goal version. A stale request fails before it can overwrite newer data.
- The owner’s effective branch selects the policy, with the company policy as fallback. Submission snapshots the applicable stages and approvers. Closing the final stage and applying the approved change happen in one transaction.
- For **Add change**, the entered delta is stored with the resulting approved total. The first delta starts from the measurement baseline.

Start with [goal persistence](../src/infrastructure/goals.rs), [approval persistence](../src/infrastructure/approvals.rs), or [rollup SQL](../migrations/0019_aligned_goal_progress.sql) when changing these behaviors.

## Verify changes

Run from the repository root with PostgreSQL running. SQLx integration tests create temporary databases, so use a local role that can create databases and run the schema migrations.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
DATABASE_URL=postgres://employee_performance:employee_performance_dev@127.0.0.1:55432/employee_performance cargo test --locked
npm --prefix web run build
```

When changing a route or DTO, regenerate both API artifacts and commit them with the Rust and Vue changes.

```sh
cargo run --locked --bin employee-performance -- --openapi > openapi.json
npm --prefix web run generate:api
```

Add database changes as new migrations. The application startup and provisioning command both run migrations. The work assignment schema uses the PostgreSQL `btree_gist` extension.

## Background jobs

The separate Rust worker runs goal and review cycle scheduling and processes review availability emails. Start the API once to apply the application migrations, then initialize River in the same PostgreSQL database and start the worker in a separate terminal.

```sh
cargo run --locked --bin migrate_jobs
cargo run --locked --bin review_worker
```

The worker reuses the SMTP settings documented in [Setup](SETUP.md) and builds links from `APP_UI_ORIGIN`. Start Mailpit with `docker compose --profile identity up -d mailpit` to test locally. Open its inbox at `http://127.0.0.1:8025`. Without `ONBOARDING_SMTP_HOST`, the worker still generates cycles and records availability events. Delivery resumes when a worker starts with SMTP configured.

River retries SMTP failures. The worker records successful delivery and skips tasks that are no longer actionable. Delivery uses a stable SMTP Message-ID on retry. If SMTP accepts a message but disconnects before acknowledging it, a retry can still deliver another copy.
