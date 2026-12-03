# Employee Performance

Employee Performance is a multi-tenant application for managing company structure, employees, goals, approvals, and review cycles. The backend is a Rust API using Axum and PostgreSQL. The frontend is a Vue 3 and TypeScript app. Keycloak provides sign-in.

## Run locally

Install a current stable Rust toolchain with Cargo, Node.js with npm, and Docker with Compose. From the repository root, copy the environment template for a fresh checkout and start the services.

```sh
cp -n .env.example .env
docker compose --profile identity up -d --wait postgres keycloak mailpit
npm --prefix web ci
```

Start the API from the repository root. It applies the application migrations on startup.

```sh
cargo run --locked --bin employee-performance
```

Once the API is healthy at `http://127.0.0.1:3000/api/health`, initialize River and start the Rust worker in a second terminal. The worker runs recurring cycles and sends review availability emails when SMTP is configured. It uses the existing PostgreSQL database.

```sh
cargo run --locked --bin migrate_jobs
cargo run --locked --bin review_worker
```

Start Vue in a third terminal.

```sh
npm --prefix web run dev
```

Open the [local app](http://127.0.0.1:5173/). Use the same hostname shown in the URL for sign-in and API requests. For local email, configure SMTP and check delivery in [Mailpit](http://127.0.0.1:8025). See the [review email setup](docs/SETUP.md#review-email-delivery). Values supplied in the process environment take precedence over the local `.env` file.

For a fresh database, provision a company and its first administrator invitation.

```sh
cargo run --bin provision_company -- "Demo Company" "Demo Company Ltd" demo admin@example.test
```

Create a user with that same verified email and a password in the local Keycloak realm. In the app, choose **Use an invitation** and enter the token printed by the provisioning command. Keep the token private. See the [developer guide](docs/DEVELOPMENT.md) for service URLs and onboarding setup.

## Current scope

- Company switching, branch hierarchy, workforce structure, employee records, memberships, and role-based access.
- Goal creation, editing, alignment, progress tracking, and a request inbox with sequential or parallel approvals.
- The worker generates recurring goal and review cycle drafts on their configured schedules in the company’s time zone.
- Individual goal repeat schedules and approval notification records are stored. Automatic goal repeat generation, date-boundary rollup jobs, and approval email delivery still need worker integration.
- Review templates and rating scales, recurring review periods, parallel or ordered reviewer tasks, score previews, and per-employee result release.
- Company admins can assign an Individual Goal to several employees from **Create goal**, with branch approvals and optional per-employee overrides.

## Deployment and setup

- [Deployment guide](docs/DEPLOYMENT.md) for release builds, runtime settings, HTTPS routing, and upgrades.
- [Fresh-install checklist](docs/SETUP.md) for company setup, first sign-in, and troubleshooting.

## Developer resources

- [Developer guide](docs/DEVELOPMENT.md) for architecture, verification, and API schema generation.
- [Goals design](docs/superpowers/specs/2026-11-23-goals-and-progress-design.md) and [implementation plan](docs/superpowers/plans/2026-11-23-goals-and-scheduling.md).
- [Project handoff](docs/HANDOFF.md) for historical context and Keycloak onboarding configuration.
