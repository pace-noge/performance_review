# Employee Performance project handoff

## Current checkpoint

The Review Cycle workflow passed end-to-end verification against an isolated API and PostgreSQL database. The local API and separate Rust worker use the shared PostgreSQL database, with River delivering review availability emails. Local startup is documented in the [README](../README.md#run-locally) and [setup guide](SETUP.md#background-worker).

The backend refactor applies modular monolith boundaries, SOLID, Clean Architecture, and DTOs one workflow at a time. The architecture audit and both completed Goals and Approvals slices are in the [refactor checkpoint](superpowers/plans/2026-11-24-review-cycle.md#refactor-checkpoint).

- Goals owns preparation of effective dates, validation of proposed progress batches, and applying progress.
- The application layer chooses between applying progress immediately and creating an approval request. PostgreSQL still owns locking, savepoint validation, and commit.
- The domain owns approval stage rules and the application layer coordinates decisions. The adapter commits the final decision and approved goal write atomically. Access now owns the shared employee and company-local date lookup. All 59 Rust tests passed, and the OpenAPI export matched the baseline.

The company write lock now lives in shared PostgreSQL transaction support. All 25 targeted tests passed, and OpenAPI matched the baseline.

Goals now exposes separate read and write application interfaces. All 31 library and targeted tests passed and OpenAPI matched the baseline.

Reviews now uses a Goals-owned PostgreSQL interface for eligibility counts and launch snapshot source data. The 28 relevant tests passed, including a focused rerun with snapshot assertions. OpenAPI matched.

Settings now owns effective approval policy lookup. All 31 targeted and library tests passed, including disabled branch override coverage. OpenAPI matched.

Goal approval HTTP handlers now use focused application interfaces for request listing, proposals, progress submissions, and decisions. All 31 targeted and library tests passed and OpenAPI matched.

The worker now owns the cross-feature scheduling loop. All 24 recurrence, notification, Goals, and HTTP tests passed, and OpenAPI matched.

Goal reporting has a focused application read interface with explicit page and export options. All 25 targeted and library tests passed and OpenAPI matched.

Workbook export coordination now lives in the application layer. The XLSX adapter owns rendering, and the HTTP response headers are unchanged. All 25 targeted and library tests passed and OpenAPI matched.

The branch, employee, and organization HTTP handlers now depend on focused Workforce application interfaces. All 13 targeted tests passed and OpenAPI matched.

Branch reads and writes now use separate application interfaces. Employee and organization directories depend only on branch listing. All 13 targeted tests passed and OpenAPI matched.

Employee directory reads now use a separate application interface from employee and assignment writes. All 13 targeted tests passed and OpenAPI matched.

Organization directory reads now use a separate application interface from organizational record writes. All 13 targeted tests passed and OpenAPI matched.

Settings HTTP handlers now use separate read and write application interfaces. All 24 targeted tests passed with one build job and OpenAPI matched.

Membership listing and access updates now use separate application interfaces. All 13 targeted tests passed and OpenAPI matched.

Onboarding HTTP handlers now use focused application interfaces. All 12 targeted tests passed and OpenAPI matched.

Session and company access handlers now use focused application interfaces. All 16 targeted tests passed and OpenAPI matched.

Recurring goal-cycle and review-template handlers now use application interfaces. All 36 targeted and library tests passed and OpenAPI matched.

HTTP dependency assembly now lives in its own state module. All 59 Rust tests passed and the authenticated router startup check passed. A follow-up fixed default scoring for points and rating indicators and clarified template validation. Nine template tests and the Vue build passed. OpenAPI matched.

Authenticated route registration now lives in its own router module. All 61 Rust tests passed, the live router smoke check verified auth methods and headers, and OpenAPI matched.

The acceptance audit is recorded in the [refactor plan](superpowers/plans/2026-11-24-review-cycle.md#acceptance-audit-after-the-boundary-refactor). All 61 Rust tests, the OpenAPI and generated client comparisons, and the Vue build passed. The audit identified remaining adapter ownership, goal-edit validation, and DTO coverage work.

Goal-edit normalization and validation now live in Goals. All 31 library and targeted tests passed, and OpenAPI matched.

Goals reads and writes now use a dedicated `PostgresGoals` adapter backed by the existing pool. All 34 targeted and library tests passed, and OpenAPI matched.

Approvals now has a dedicated `PostgresApprovals` adapter backed by the existing pool. All 31 targeted and library tests passed and OpenAPI matched.

Four new review wire-format tests cover tagged variants, nullable fields, decimal strings, and legacy templates and periods. All 26 targeted and library tests passed, and OpenAPI matched.

Review answer payloads now convert at the HTTP boundary. All 26 targeted and library tests passed, and OpenAPI matched byte for byte.

Review task scores, template preview scores, and released scores and legends now use explicit score-band DTOs. All 26 targeted and library tests passed, and OpenAPI matched byte for byte.

Rating-scale list, create, and update now use explicit rating-level DTOs. All 27 targeted and library tests passed, and OpenAPI matched byte for byte.

Nested review-template definitions and all seven question types now map through explicit HTTP DTOs for template management, previews, review tasks, and releases. All 28 targeted and library tests passed, and OpenAPI matched byte for byte.

Review-period configuration and recurrence now use explicit HTTP DTOs. Round-trip tests cover nullable legacy defaults, decimal weights and thresholds, peer nomination, and repeat settings. All 29 targeted and library tests passed, and OpenAPI matched byte for byte.

Review-cycle draft creation, updates, and list responses now map default employee assignments through explicit HTTP DTOs. Round-trip coverage verifies empty and ordered employee lists and revision values. All 30 targeted and library tests passed, and OpenAPI matched byte for byte.

Reviewer roles and review purposes now use explicit HTTP enums wherever the API declares these enum schemas. Round-trip tests verify all eight wire values. All 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Review templates and rating scales now use a dedicated PostgreSQL adapter backed by the existing pool. Integration coverage verified tenant and role restrictions, concurrent publishing, and version history. All 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Review-cycle and period drafts now use a dedicated PostgreSQL adapter backed by the existing pool. Integration tests covered tenant isolation, revision conflicts, period reference validation, recurrence, and launch. All 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Recurring review periods now use a dedicated PostgreSQL adapter in both the API and the worker. Concurrent generation coverage verified that one due occurrence creates one draft. The worker target compiled, all 31 targeted and library tests passed, and OpenAPI matched byte for byte.

Reviewer setup and review task persistence now use dedicated PostgreSQL adapters, including the launch transaction in the review task repository. Integration coverage verified authorization, nominations, concurrent launch retries, and task workflows. All 31 targeted and library tests passed, the worker compiled, and OpenAPI matched byte for byte.

Review-result previews and releases now use a dedicated PostgreSQL adapter. Integration coverage verified tenant and reviewee authorization, concurrent release retries, and released snapshot stability. All 31 targeted and library tests passed, the worker compiled, and OpenAPI matched byte for byte.

Recurring goal cycles now use a dedicated PostgreSQL adapter in the API and worker. Integration coverage verified tenant-scoped listing and updates, employee access restrictions, single generation under concurrent workers, and pausing on name conflicts. All 34 targeted and library tests passed, the worker compiled, and OpenAPI matched byte for byte.

Goal report pages and XLSX exports now read through a dedicated PostgreSQL adapter. Integration coverage verified filters, pagination, tenant visibility, and notes. Workbook tests covered filtered and empty exports. All 34 targeted and library tests passed, and OpenAPI matched byte for byte.

Branch reads and writes now use a dedicated PostgreSQL adapter. Employee and organization directories reuse the branch lookup. All 20 targeted and library tests passed, including tenant scope, hierarchy updates, and workforce history. OpenAPI matched byte for byte.

Employee directory reads, employee writes, and assignment changes now use a dedicated PostgreSQL adapter. All 20 targeted and library tests passed, including branch-scoped visibility after transfers and assignment history. OpenAPI matched byte for byte.

Organization units, jobs, and positions now use a dedicated PostgreSQL adapter. All 20 targeted and library tests passed, including branch visibility and hierarchy cycle validation. OpenAPI matched byte for byte.

Company settings now use a dedicated PostgreSQL adapter. All 35 targeted and library tests passed, covering approval policies, branch overrides, goal categories, and progress-date permissions. OpenAPI matched byte for byte.

Membership reads and writes now use a dedicated PostgreSQL adapter. All 23 targeted and library tests passed, covering employee links, role grants, and last-admin protection. OpenAPI matched byte for byte.

Legacy token redemption and email invitation matching and acceptance now use a dedicated PostgreSQL adapter. All 27 targeted and library tests passed, and OpenAPI matched byte for byte.

Onboarding now uses a dedicated PostgreSQL adapter for invitation creation, identity binding, and delivery attempts. All 27 targeted and library tests passed, including retry coverage with test doubles for identity and email. OpenAPI matched byte for byte.

The provisioning CLI now uses a dedicated PostgreSQL adapter. Integration tests verified atomic company and administrator invitation creation, rollback on invalid invitations, and single-use redemption. All 26 targeted and library tests passed, the CLI compiled, and OpenAPI matched byte for byte.

The access audit found three remaining ports on `PostgresAccess` for membership lookup, company listing, and verified sign-in identity. Session storage uses its own adapter, as do invitations, onboarding, and provisioning. A source scan found no infrastructure or web framework dependencies in the application and domain layers. The full Rust suite passed with 70 tests. OpenAPI and the regenerated TypeScript client matched byte for byte, and the Vue production build passed.

Employees, memberships, settings, and organization use the shared application CompanyDataError. OrganizationError remains available as a compatibility alias. PostgreSQL constraint handling and HTTP status mappings were preserved. All 70 Rust tests passed and OpenAPI matched byte for byte.

Shared review errors, authorization, and HTTP response mapping now live outside the template module. TemplateError and the existing authorization export remain available for compatibility. All 32 targeted and library tests passed, including status and field-message coverage, and OpenAPI matched byte for byte.

The backend architecture acceptance audit is complete. All 71 Rust tests passed. OpenAPI and the generated TypeScript client matched byte for byte, and the Vue production build passed.

KPI draft storage and company-admin use cases are in place. Tests verified shared targets, explicit zero overrides, tenant scoping, and concurrent revision checks. All six targeted tests passed and OpenAPI matched byte for byte.

KPI submission now snapshots branch assignments, effective targets, and approvers. A disabled policy activates its branch immediately. Invalid routing leaves the draft untouched. All 22 KPI, Goals, and HTTP tests passed, and OpenAPI matched byte for byte.

KPI branch approval reads and decisions now use a focused PostgreSQL adapter. Concurrent duplicate votes, explicit stage selection for parallel requests, and branch-specific activation and rejection passed integration verification. All 38 targeted and library tests passed, and OpenAPI matched byte for byte.

Active KPI target changes can now be proposed. A dedicated policy controls whether changes apply immediately or await approval. Coverage verifies reset to default, stale revisions, concurrent proposals, and recorded-branch routing after a transfer. All 23 targeted Rust tests and the Vue build passed. OpenAPI and the typed client include the settings workflow.

Target revision reads and decisions now enforce approver access. Tests verified that duplicate votes apply a target only once, rejection preserves the approved target, and an approved reset restores the KPI default. All 23 targeted Rust tests passed and OpenAPI matched byte for byte.

KPI draft, submit, target change, and approval endpoints now use explicit HTTP DTOs. All 23 targeted Rust tests and the Vue build passed. OpenAPI additions preserved existing operations and use unique KPI operation IDs.

The KPI API now exposes administrator branch outcomes, an actionable approver inbox, and employees’ own active assignments. All 23 targeted Rust tests passed, the OpenAPI changes were additive, and the generated client and Vue build passed.

The KPI creation and target approval workspace is complete. Administrators can create and submit drafts, see branch outcomes, and propose changes. Approvers can review creation and target requests. Employees can see their active KPI assignments. All 75 Rust tests, the Vue build, and the isolated browser workflow passed. The [implementation plan](superpowers/plans/2026-11-30-kpi-creation.md#verification) records the verification.

KPI reviewer assignment is complete. Administrators can set a shared reviewer and employee overrides across branches. Reviewers see cleared assignments under **KPIs to review**. All 75 Rust tests, the Vue build, and isolated browser verification passed. See the [reviewer assignment verification](superpowers/plans/2026-11-30-kpi-reviewer-assignment.md#verification).

KPI check-ins are complete. Admins configure each assignment's updater list, and updaters can enter dated actuals using Latest value or Accumulate. All 77 Rust tests and the Vue build passed. The [implementation plan](superpowers/plans/2026-11-30-kpi-check-ins.md#verification) records isolated browser and HTTP verification.

Bulk Goal draft storage and application use cases are in place. Tests cover shared and overridden decimal targets, reviewer choices, updater defaults, tenant isolation, and stale draft revisions. All 27 targeted Rust tests passed and OpenAPI matched byte for byte.

Bulk Goal submission now snapshots each branch's policy, approvers, and targets from the frozen draft. Approval-disabled branches create Individual Goals in the submission transaction. Invalid routing rolls back the batch. Linked Goals enforce their explicit updater list, and designated reviewers can open goal details. All 27 targeted Rust tests passed and OpenAPI matched byte for byte.

Pending bulk Goal branches now support ordered and parallel votes. The final decision writes the branch outcome and creates its Goals in one transaction. PostgreSQL tests covered retries, rejection, and routing after transfers and policy edits. All 27 targeted tests passed and OpenAPI matched byte for byte.

Linked Goals now support active target revisions under the assignment's recorded branch policy. All 27 targeted tests passed, including transfer routing, concurrent votes, recalculation from saved actuals, rejection, and restoring the shared default. OpenAPI matched byte for byte.

Legacy KPI migration now has tenant-qualified assignment and check-in mappings and a paginated, company-admin read-only API preview. It distinguishes draft, pending, cleared, and rejected records and flags pending target changes and possible Goal overlaps. All 28 targeted Rust tests passed, and the generated client and Vue build passed.

The backend can import a cleared legacy assignment into a new unscored Individual Goal. It copies check-ins, keeps source evidence and target references, and makes imported progress and target writes read-only on the KPI side. Concurrent retries returned the same Goal in PostgreSQL. All 28 targeted Rust tests and the Vue build passed.

The importer can now link a cleared KPI assignment to an explicitly selected compatible Goal. It keeps the Goal’s measurement rules and rejects a destination with existing progress for manual resolution. PostgreSQL integration tests cover linking, incompatible destinations, and progress conflicts.

The importer accepts an optional scoring direction and baseline when creating a new Individual Goal. It validates those settings against the legacy target and values using Goals measurement rules. Accumulated KPIs retain a zero baseline to preserve their actuals. Existing Goal links use the destination’s measurement, and imports with no scoring configuration retain their unscored history.

Migrated Goals accept new actuals through the normal Goals update screen and approval workflow. Only the copied updater list can submit. The update keeps the imported latest-value or accumulated mode, and tracking-only Goals keep their history and remain unscored.

The backend lets company administrators enable scoring on a tracking-only imported Goal. It uses the latest approved actual, preserves the measurement row and check-ins, and records a new Goal version. Closed Goals and Goals with pending progress approvals are blocked from conversion.

The administrator migration API can import a cleared assignment to a new or explicitly selected existing Goal and enable scoring on an imported tracking-only Goal. The write routes require a trusted origin and company administrator access. The API returns distinct errors for overlap confirmation, history conflicts, incompatible Goals, and invalid scoring.

Company administrators can use **Goals → KPI migration** to preview paginated legacy assignments, import cleared records, select a suggested Goal, confirm a new Goal when overlaps exist, and configure scoring during or after import.

Converted KPI check-in history now links to the destination Goal and remains read-only. An isolated Chromium run against the real API and PostgreSQL verified that the cleared assignment imported, the pending branch stayed pending, and a second import returned the same Goal. Employee and cross-company import attempts were denied. The employee could still view source evidence and follow **Open Goal**. PostgreSQL confirmed one Goal and one check-in mapping, matching decimal values, dates, author, and evidence. All 81 Rust tests and the Vue build passed.

PostgreSQL tests now use actual legacy approval decisions to clear a pending assignment and apply a pending target change before importing. The target change carries into the Goal, and a migrated delegate can update the Goal using their copied permissions.

Company admins can now assign an imported Goal to an active Goal Cycle under **Goals → KPI migration**. The cycle must cover the whole Goal period. Assignment creates a Goal version and keeps approved progress and check-ins.

The launched Review Cycle integration test now uses a real KPI import, Goal Cycle assignment, and Goal closeout. Two launch attempts produce one snapshot for the imported Goal, with its exact 80.25% progress. All three review-cycle tests passed, including the separate weighted scoring test.

The Review Cycle integration test now releases a weighted result to the employee. A 60% manager questionnaire weighted at 60% and the imported Goal’s 80.25% weighted at 40% produce 68.10%. The released result contains the expected score, Goal average, and rating band. All three Review Cycle tests passed.

The company-admin bulk assignment API supports creating, reading, and updating drafts, submitting a saved revision, and reading current recipient outcomes by branch. Outcomes include pending, active, or rejected status and the linked Goal when active. Ten targeted Rust tests and an authenticated HTTP smoke test passed, covering exact decimal round-trips, stale submissions, branch outcomes, and access restrictions. OpenAPI, client generation, and the Vue build passed.

The bulk assignment API now lists company batches in pages of 50, ordered by most recent start date and batch ID. Each row includes draft or submitted status, recipient count, and the current draft revision.

The bulk Goal approval API exposes the approver’s pending branch and target requests, actionable stage numbers, target change values, and stage-specific decision endpoints.

The existing **Approvals** inbox now has a separate, paginated Goal assignment section alongside legacy KPI approvals. Branch approvals show the Goal period, measurement, and recipient targets for that branch. Target requests show the employee and both target values. Approvers can vote on an eligible stage from the same screen. An isolated browser run verified the branch review dialog, a successful vote, removal from the inbox, and the linked active Goal. All 11 targeted Rust tests and the Vue build passed.

Company administrators can submit an active recipient’s target override or restore the batch’s shared target through the bulk assignment API. The existing approval policy determines whether the change applies immediately or awaits a vote. Recipient outcomes show the effective target, Goal version, and any pending target request.

Company administrators can use **Goals → Assign to employees** to find and edit drafts, select employees across branches, configure shared measurements and recipient overrides, submit assignments, and manage targets from branch outcomes. The Vue build and an isolated browser test passed. The browser test covered saving a draft, selecting an employee, submitting a branch that clears immediately, and changing an exact decimal target.

An isolated browser run verified a mixed bulk batch. North activated immediately with an 80.25 override, South held the shared target of 100 pending approval, and South activated after the approver voted. A delegated updater recorded 40.125 against North’s target and saw 50% progress. A read-only count in the local development database found zero unconverted active assignments, pending legacy branch approvals, pending target changes, or legacy drafts. All 84 PostgreSQL-backed Rust tests passed, including legacy reconciliation and the released weighted review result.

The service is a new deployment. The workspace uses **Goals → Create goal**, **Goals → Bulk assignments**, and **Approvals** for bulk Goal work. Legacy KPI pages remain available through direct links for historical records and migration fixtures. See the [Goals consolidation plan](superpowers/plans/2026-11-30-goals-bulk-assignment-consolidation.md).

Bulk Goal drafts now have an optional Goal Cycle. The cycle must be active at submission and cover the whole batch period. Immediate and pending branches inherit the saved cycle when their Goals are created. An archived cycle remains linked to batches that were already submitted.

Company admins can assign an active Goal Cycle to each existing open bulk Goal from its recipient row. The cycle must cover the full Goal period. The change preserves progress and history and waits for pending target changes to resolve.

Create Goal uses one form for Individual Goals. Company admins can select multiple employees in **Owner**. Shared dates, cycle, measurement, and alignment are entered once, and recipient overrides appear when needed. **Bulk assignments** lists drafts and outcomes. Drafts reopen in the same Create Goal form.

The Goals list now includes **My responsibilities**, which finds owned Goals, designated reviews, and delegated progress work. Review-only access can open Goal details. Progress entry continues to use the existing updater rules.

PostgreSQL integration coverage verifies that a two-recipient bulk assignment produces one report row per Goal, and that a review launch and retry snapshots only the reviewed employee’s Goal once. The released result blends the 90% bulk Goal and 80.25% imported Goal with the 60% questionnaire to produce 70.05%.

PostgreSQL regression coverage verifies that removing an Individual Goal’s delegated updater through the ordinary Goal edit workflow removes it from the former updater’s responsibilities and blocks detail access and progress submission. The owner keeps the original check-in history and approved progress.

An isolated Chromium session opened the released PostgreSQL fixture through **Reviews → My Review Results**. The employee saw 70.05 out of 100, the **Meets expectations** rating, the Goals component at 40% of the manager role score, and the released feedback.

**Approvals** is the common workspace for ordinary Goal requests and multi-employee assignment requests. **Goals → My requests** still shows requests the current user submitted. **Settings → Approval policies** uses Goal terminology for all five workflows while continuing to read and write the existing policy keys. Legacy KPI screens remain reachable by direct link.

The fresh-install rehearsal started with empty PostgreSQL databases. The provisioner, River migrations, and worker startup passed. The Review Cycle integration fixture now provisions the company and redeems its first administrator invitation with a verified fixture identity before exercising Goals and a weighted review release. An isolated browser opened the result and showed **70.05 / 100**. The [setup checklist](SETUP.md) now describes the current Goal assignment, approval, and review flow.

A fresh local Keycloak realm and Mailpit instance passed the identity rehearsal. Chromium redeemed the first admin invitation through Keycloak and signed in again without a token. Mailpit captured a Keycloak password-setup email and exactly one River-backed review notification. The setup checklist includes the realm discovery check because container startup can finish before realm import.

An isolated HTTPS proxy check verified the exact HTTPS callback in the authorization redirect, PKCE S256, a Secure login cookie, and rejection of a mismatched origin. A Chromium test with an HTTPS app origin and a fresh local Keycloak realm verified callback completion, first-admin invitation redemption, returning-user sign-in, and a Secure, HttpOnly, SameSite=Lax session cookie. An isolated SMTP relay verified that the River-backed review notification negotiates STARTTLS before authenticating and delivering the email. Verification on the deployed domains and through the configured SMTP relay remains pending. The [deployment guide](DEPLOYMENT.md) includes the worker and migration binaries and the hosted verification checklist.

## Laptop staging

The laptop staging app is at `https://localhost:41673`, with Mailpit at `http://127.0.0.1:8025`. The test account and local HTTPS certificate are in `target/laptop-staging`. The environment shares the local PostgreSQL server and uses the dedicated `employee_performance_staging` database. Keycloak and Mailpit run in the `ep_laptop_staging` Compose project. The API, review worker, and HTTPS proxy run in the transient user units `ep-stage-api`, `ep-stage-worker`, and `ep-stage-proxy`.

Chromium verified first-admin invitation redemption, returning sign-in, and secure session cookies. Mailpit received the Keycloak password setup email and one review notification. River completed the review job after retrying with a CA-signed Mailpit SMTP certificate. Laptop staging uses a local HTTPS certificate, Keycloak's HTTP development issuer, and a local mail sink. A public TLS identity endpoint and external SMTP delivery require hosted infrastructure.

The staging HTTPS API accepted an Individual Goal and a check-in, and returned 90% progress. In a separate PostgreSQL fixture, Chromium approved a delegated Goal check-in through the Approvals page. The test verified that the approved value became 65 and a stale request remained pending. In the ordered review fixture, Chromium launched the period, submitted the manager's 60-point questionnaire, released the result as an admin, and opened it as the employee. The employee saw 70.05 out of 100, Meets expectations, the Goals component at 40% of the manager role score, and the released feedback. Both browser workflows used isolated databases and a temporary copy of the staging HTTPS proxy.

## Historical checkpoint from 2026-11-23

The sections below describe the original workforce milestone.

## What works

- Keycloak sign-in, first-time invitation redemption, server-managed sessions, company selection, and sign-out.
- One legal company per tenant, with branches and company- or branch-scoped roles. The Admin One–based Vue workspace renders navigation using the active company's permissions.
- Branches, organizational units, jobs, and positions. Company admins manage shared records, and branch admins manage positions in their granted branches.
- Employee profiles with a stable app UUID and a company-issued ID. Effective-dated work assignments retain branch, position, and manager history when employees transfer.
- Email invitations with branded account setup, explicit invitation acceptance, employee links, role grants, and membership status. The last active company admin is protected.
- Company profile and approval settings. Admins can configure a company default and branch overrides, ordered stages, all-or-at-least-one completion rules, and manager, named employee, job, or position selectors.
- Admin Overview shows active employee and position counts and a workforce breakdown by branch.

Implementation checks passed with 17 Rust tests against local PostgreSQL, Clippy, the Vue production build, and Chrome signup and second-company invitation tests using Mailpit and disposable Keycloak and database records.

## Run locally

From the project root, start the development services and make sure `.env` exists. Copy `.env.example` only when setting up a new local checkout. Deployment settings are supplied through environment variables, which take precedence over the local file.

```sh
docker compose --profile identity up -d postgres keycloak mailpit
```

Run these in separate terminals:

```sh
cargo run --bin employee-performance
```

```sh
npm --prefix web ci
npm --prefix web run dev
```

Open `http://127.0.0.1:5173/`. On the existing local database, the Demo Company user `admin-example` has already redeemed their invitation and can leave the token field blank. New environments need a company provisioned with `provision_company` and a Keycloak user with a matching verified email. The API applies PostgreSQL migrations on startup. The work assignment migration requires `btree_gist`.

## Email onboarding

In local development, Mailpit captures invitations at `http://127.0.0.1:8025`. For a fresh environment, generate a dedicated service-client secret, supply the client ID and secret to `dev/keycloak/configure-onboarding.py` in the process environment, then set the onboarding variables shown in `.env.example`. The script updates the existing development realm and keeps its users. Restart the API after setting the variables.

In deployment, configure a TLS-protected accounts hostname for Keycloak, enable the Employee Performance login and email themes, and allow the exact application `/invitations` URL for the browser client. Configure Keycloak's sender and SMTP relay for setup email. Configure the API's SMTP relay and sender for existing-account invitation email. Assign the dedicated Keycloak service client the user-management permissions and the default `kc-admin-api` scope required by Keycloak 26.8.2. Define `ep_provisioned` as a managed user-profile attribute that only administrators can view or edit. Supply the service secret and SMTP credentials through deployment environment variables. Keep the OIDC issuer identical to the branded realm URL in the API.

Outstanding tokens are accepted through **Use an invitation** on the sign-in page. New email invitations are managed from **Users and access**. Mail delivery can be retried or revoked from the invitations list.

## Implementation map

- `src/application/`, `src/domain/`, `src/infrastructure/`, and `src/presentation/http/` contain the Rust use cases, domain policies, adapters, and HTTP DTOs.
- `web/src/layouts/AdminShell.vue` provides the shared workspace shell. The organization and administration screens live in `web/src/organization/`.
- `migrations/` contains the schema through `0009_email_onboarding.sql`.
- `openapi.json` is exported from the Rust API, and `web/src/api/schema.d.ts` is generated from it. Regeneration commands are in the [workforce implementation plan](superpowers/plans/2026-11-22-company-workforce-foundation.md).

## Background jobs

The River Core adapter is available in `src/infrastructure/jobs.rs`. Apply River's migrations to the separate `app_jobs` schema with `cargo run --bin migrate_jobs` using the same PostgreSQL connection as the API. Run this during deployment before starting services that use the queue. The provisioned migration role needs permission to create the schema. Start `cargo run --locked --bin review_worker` as a separate process for recurring cycles and River-backed review availability emails. Individual goal repeat and goal approval handlers remain pending.

## Original KPI design notes from the workforce milestone

Brainstorm the KPI creation screen and submission data before implementation. The approved foundation calls for selecting employees across branches, evaluating each branch's policy, and activating each branch's assignments independently. Reviewer assignment is a separate workflow with a shared reviewer and employee-level overrides. The approval settings are saved today. Request routing, decisions, KPI assignments, reviewer assignment, and the approval inbox are still pending.

Read the [foundation design](superpowers/specs/2026-11-22-employee-performance-foundation-design.md) and [pages and data blueprint](superpowers/specs/2026-11-22-employee-performance-pages-and-data.md) before reopening that discussion.
