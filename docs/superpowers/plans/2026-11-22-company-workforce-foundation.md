# Company and Workforce Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver a Rust web app where authorized users can set up a company, manage its workforce, and retain employee work assignment history.

**Architecture:** A Rust API uses PostgreSQL for tenant-scoped persistence. A separately built browser UI calls the API through typed JSON contracts. OpenID Connect authenticates users, and the API authorizes actions through company memberships and scoped grants.

**Tech Stack:** Proposed Rust stable, Axum, Tokio, SQLx, PostgreSQL, and OpenID Connect. Vue 3, TypeScript, Vite, and Tailwind CSS for the web UI. The signed-in shell adapts Admin One (MIT). Utoipa, openapi-typescript, and openapi-fetch for the API contract and typed client.

**Spec:** [Foundation design](../specs/2026-11-22-employee-performance-foundation-design.md) and [pages and data blueprint](../specs/2026-11-22-employee-performance-pages-and-data.md).

## Global constraints

- Each tenant represents exactly one legal company. A company owns its branches and workforce records.
- Employee IDs issued by companies are required text and unique within a company. Application relationships use the stable internal UUID.
- Each employee has at most one work assignment on any date. Effective dates use the company time zone and a half-open interval.
- Cross-company links are rejected by application checks and composite foreign keys.
- This milestone delivers the first eight screens plus an administrative Overview. Settings includes the company profile and configurable approval policies. The five KPI and approval execution screens follow the KPI design discussion. Company group features are deferred.
- Test through normal routes and persistence. Use an isolated PostgreSQL test database with migrations applied and a local test identity provider. Save each task as a commit where a writable Git checkout exists.

## Review focus

- A valid login facing another company's URL does not gain access. Task 1.
- A branch grant does not expose company-wide settings or another branch's records. Task 2.
- A tenant-issued identifier retains leading zeroes and can recur in another company. Task 3.
- Concurrent assignment writes cannot create overlapping periods. Task 4.
- A transfer preserves history and changes branch-scoped visibility on its effective date. Task 4.

## Clean Architecture and DTO boundaries

Dependencies point inward. Domain code uses Rust types and business rules. Application use cases depend on domain types and define the ports they need. HTTP handlers and infrastructure adapters call those use cases or implement their ports. The composition root wires concrete adapters to use cases.

| Path | Responsibility |
|---|---|
| `src/domain/` | Access rules, employee identity, organization and work assignment invariants. No framework, serialization, or persistence dependencies. |
| `src/application/` | Use cases, company context, repository and identity-provider ports, application commands and results. |
| `src/presentation/http/` | Axum routes, JSON request and response DTOs, and HTTP error mapping. |
| `src/infrastructure/` | PostgreSQL repositories and row mappings, OIDC and session adapters. |
| `src/main.rs`, `src/lib.rs`, `src/state.rs` | Startup and dependency wiring. HTTP state holds use cases and session services. |
| `src/bin/provision_company.rs`, `migrations/`, `tests/` | Operator entry point, database migrations, and API verification. |
| `web/` | Independently built UI, client-side navigation, and typed API client. |

- HTTP DTOs carry JSON or route input. Map them to application commands such as `CreateEmployee` and `ReplaceWorkAssignment`; obtain actor and tenant context from the verified session and scoped route, never from form input. Commands use domain IDs and value types.
- Use cases return application results or read models. Map these to JSON response DTOs. Keep SQLx row types private to the PostgreSQL adapter and map them at the repository boundary.
- Validate input shape in the HTTP layer, enforce authorization and coordinate writes in use cases, enforce business invariants in the domain, and back tenant ownership, uniqueness, and non-overlap with database constraints.
- Use ports for business-driven operations such as employee creation and atomic assignment replacement. Keep transaction and pool types inside infrastructure. Use existing boundary types directly when no mapping is needed.
- Test domain rules directly, use cases with test adapters, and the HTTP and persistence boundaries with integration tests.

Shared application interfaces use `CompanyContext { company_id, membership_id, user_id, grants }` and typed errors. HTTP state and route extraction load the authorized context through an application use case. The permission policy in `src/domain/access.rs` evaluates the verified context's grants.

### API contract and frontend development

Start PostgreSQL and Keycloak with `docker compose --profile identity up -d postgres keycloak`. Copy `.env.example` to `.env` if a local file does not exist. Settings supplied in the process environment take precedence. From the project root, run `cargo run --bin employee-performance` and `npm --prefix web run dev` in separate terminals. Open `http://127.0.0.1:5173`. Vite serves the UI and forwards `/api` to the local Axum process.

After changing an HTTP DTO or endpoint, export the contract with `cargo run --quiet --bin employee-performance -- --openapi > openapi.json`, then run `npm --prefix web run generate:api` and `npm --prefix web run build`. The JSON contract and generated TypeScript definitions are committed together with the Rust changes when Git is available.

## Task 1 — Company provisioning and sign-in

**Files:** `Cargo.toml`, `src/main.rs`, `src/lib.rs`, `src/state.rs`, `src/application/auth.rs`, `src/infrastructure/oidc.rs`, `src/presentation/http/auth.rs`, `src/domain/access.rs`, `src/application/access.rs`, `src/bin/provision_company.rs`, `migrations/0001_access.sql`, `migrations/0002_sessions.sql`, `tests/access.rs`, `tests/session.rs`.

- [ ] Add `authenticated_user_only_sees_active_memberships`. Seed a user active in company A and absent from company B. Assert GET /api/companies lists A, a direct request to B returns 404, and a revoked A membership loses access on the next request.
- [ ] Run `cargo test --test access` and confirm the access test fails before the routes exist.
- [ ] Create the companies, users, invitations, memberships, and scoped grant tables. Add the operator command to create one company and its pending admin invitation atomically. Add `require_company(ports: &impl AccessPorts, user_id: Uuid, company_id: Uuid) -> Result<CompanyContext>`.
- [ ] Implement API-owned sign-in, OIDC callback, logout, company selection, and the authenticated API route prefix `/api/companies/{company_id}`. The UI starts sign-in through a browser navigation to the API and renders company selection from the authenticated JSON endpoint. Use issuer and subject as the durable user identity. Bind invitation acceptance to a verified email and a single-use expiring token. Use server-side revocable sessions with secure cookies and CSRF protection for state-changing API requests. Serve the UI and API behind one browser origin using a reverse proxy in deployment and a UI dev proxy locally. Send single-membership users straight into their company.
- [ ] Run `cargo test --test access` and verify successful login, tenant denial, and membership revocation. Commit the access milestone.

### Local identity configuration

The optional Compose identity profile runs Keycloak at `http://127.0.0.1:8180`. Configure the app with issuer `http://127.0.0.1:8180/realms/employee-performance`, client ID `employee-performance`, and callback `http://127.0.0.1:3000/auth/callback`. The development client uses authorization code flow with S256 PKCE. Create a local Keycloak test user with a verified email matching its company invitation. Provision the first company with `cargo run --bin provision_company -- "Example" "Example Ltd" example admin@example.org` using the same `DATABASE_URL`. Enter its invitation token at first sign-in. The Keycloak realm is shared across development companies. Application memberships determine company access.

## Task 2 — Company settings and organization

**Files:** `src/application/organization.rs`, `src/infrastructure/organization.rs`, `src/presentation/http/organization.rs`, `src/domain/access.rs`, `src/application/access.rs`, `migrations/0003_organization.sql`, `tests/organization.rs`.

- [ ] Add `branch_admin_is_limited_to_granted_branch` and `reject_cross_company_and_cyclic_organization_links`. Assert a Jakarta admin cannot edit Surabaya or company settings, cross-company unit links fail, and making a parent its child's descendant fails.
- [ ] Run `cargo test --test organization` and confirm failures before the organization routes exist.
- [ ] Add branches, hierarchical organizational units, jobs, and positions. Each position belongs to a company, branch, unit, and job. Make tenant ownership part of each reference. Check unit cycles on write with company-level serialization for parent edits.
- [ ] Build Branches, Organization structure, and Settings. Expose `CompanyContext::can_manage_branch(branch_id: Uuid) -> bool` and `CompanyContext::can_manage_company() -> bool`. Company admins manage company profile, branches, shared units and jobs, and positions. Branch admins can maintain positions in their granted branch and read shared units and jobs. Settings captures display name, legal name, company code, and IANA time zone.
- [ ] Run `cargo test --test organization` and commit after the scope and referential checks pass.

## Task 3 — Employee identity and user access

**Files:** `src/application/employees.rs`, `src/infrastructure/employees.rs`, `src/presentation/http/employees.rs`, `src/application/users.rs`, `src/infrastructure/users.rs`, `src/presentation/http/users.rs`, `migrations/0004_employees.sql`, `tests/employees.rs`, `tests/access.rs`.

- [ ] Add `company_employee_id_is_text_and_unique_per_company` and `employee_number_correction_preserves_membership`. Create `00042` in two companies, reject a duplicate within A, correct A's ID to `HR-042`, and verify its linked membership still points to the same internal UUID. Add access assertions for company-admin-only invitation and grant changes.
- [ ] Run `cargo test --test employees --test access` and confirm the new cases fail before adding the features.
- [ ] Add employees and the optional tenant-safe membership link, unique per employee. Implement `create_employee(repo: &impl EmployeeRepository, actor: &CompanyContext, input: CreateEmployee) -> Result<Uuid>`, with required company-issued ID and name and a status. Company admins can create unassigned employees, including employees without a login. Build Employee list and Employee record with company-issued ID search and correction.
- [ ] Build Users and access for company admins. Allow invitation, employee linking, activation or revocation, and grants for company admin, branch admin, and employee. Keep login identity separate from the workforce record. Prevent revoking the final active company admin without another active admin.
- [ ] Run `cargo test --test employees --test access` and commit after identity and access checks pass.

## Task 4 — Work assignment history and branch directory

**Files:** `src/application/employees.rs`, `src/infrastructure/employees.rs`, `src/presentation/http/employees.rs`, `migrations/0005_work_assignments.sql`, `tests/work_assignments.rs`.

- [ ] Add `transfer_changes_current_assignment_and_preserves_history`. Given Jakarta from January 1 and Surabaya from June 1, expect Jakarta on May 31, Surabaya on June 1, both rows in history, and the same employee UUID. Assert directory visibility switches between branch admins at the boundary. Add `concurrent_assignment_writes_cannot_overlap`, plus cases for a position in the wrong branch and a manager from another company.
- [ ] Run `cargo test --test work_assignments` and confirm the new tests fail before implementing the assignment flow.
- [ ] Create work assignments with tenant-safe links to employee, branch, position, and manager. Enforce non-overlapping date ranges at the database level, end dates strictly after start dates, and matching position and branch. Allow a manager in another branch of the same company.
- [ ] Implement `current_assignment(repo: &impl WorkAssignmentRepository, company_id: Uuid, employee_id: Uuid, on: NaiveDate) -> Result<Option<WorkAssignment>>` and `replace_assignment(repo: &impl WorkAssignmentRepository, actor: &CompanyContext, employee_id: Uuid, input: ReplaceWorkAssignment) -> Result<Uuid>`. In one transaction, lock the employee and close the previous period at the replacement start before inserting the successor. Reject an overlapping or out-of-order replacement and keep the old state intact. Require company scope or authority over both source and destination branches for transfers.
- [ ] Add assignment editing and history to Employee record. Add branch, unit, job, position, and manager filters to Employees. Use the current assignment for branch-scoped directory visibility. Restrict branch admins to employee details and assignment history within their grants.
- [ ] Run `cargo test --test work_assignments`, then `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` with the PostgreSQL test database available. Smoke-test the workforce screens from a newly provisioned company through a future-dated employee transfer. Commit the workforce milestone.

## Milestone handoff

The completed workforce screens and approval settings provide tenant-scoped records for the KPI design. The settings UI can save a company policy and branch overrides. Approval requests, approval decisions, KPI submission, and reviewer assignments depend on the subsequent workflow design. PostgreSQL environments must make the btree_gist extension available for the work assignment exclusion constraint.
