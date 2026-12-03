# KPI Reviewer Assignment Implementation Plan

> For agentic workers, use superpowers:executing-plans or superpowers:subagent-driven-development. Mark each slice after verification.

**Goal** — Let company administrators assign a shared KPI reviewer and individual overrides across branches. Show reviewers their own assignments after the relevant branch activates.

**Architecture** — The KPI application owns reviewer assignment and inheritance. A PostgreSQL adapter handles tenant constraints and concurrency, while Axum DTOs and the generated Vue client define the HTTP boundary.

Approved rules: [KPI reviewer assignment](../specs/kpi-reviewer-assignment-design.md).

## 1. Storage and administration

- [x] Add `0038_kpi_reviewers.sql` with a nullable shared reviewer and reviewer revision on the KPI, and a nullable reviewer override on each assignment. Use company-qualified employee foreign keys.
- [x] Add a focused application port in `src/application/kpi_reviewers.rs` and its PostgreSQL adapter in `src/infrastructure/kpi_reviewers.rs`. Require a current company administrator. Validate new reviewers against active employees with linked active accounts in the same company. Allow any company branch.
- [x] Use the KPI row lock and reviewer revision to prevent concurrent reviewer updates. Preserve overrides for retained assignees by updating draft assignments in place. Remove overrides with removed assignees and reject stale reviewer edits when the roster changes.
- [x] Test default, override, clearing, cross-branch selection, cross-tenant rejection, stale edits, and draft roster changes in PostgreSQL.

## 2. Reviewer visibility and HTTP

- [x] Add a paginated read for the signed-in reviewer's assignments. Resolve inheritance in the KPI query and filter to active branches and the current reviewer. Verify revocation after reassignment.
- [x] Add explicit admin read and update DTOs and routes under `/api/companies/{company_id}/kpis/{kpi_id}/reviewers`. Add a reviewer list under `/api/companies/{company_id}/my-kpi-reviews`. Reuse company session and origin checks.
- [x] Verify authorization, pending and rejected branch exclusion, and draft configuration persistence. Compare OpenAPI and regenerate the Vue client.

## 3. Vue and acceptance

- [x] Add the **Reviewers** section to the saved KPI detail page for company administrators. Show the shared reviewer and each assignee's inherited or explicit reviewer. Provide employee-name and company-ID search, including across branches.
- [x] Add **KPIs to review** to the workspace. Show the employee, effective target, and period for each active assignment visible to the reviewer.
- [x] Run Rust formatting and the PostgreSQL suite, compare OpenAPI and generated types, and build Vue. In an isolated browser session, set a reviewer in draft, submit the KPI, verify visibility after branch approval, and verify access moves when the reviewer changes.

## Verification

All 75 Rust tests passed, including PostgreSQL coverage for concurrent edits, cross-tenant rejection, override removal and preservation, and activation visibility. OpenAPI additions preserved existing operations and schemas. Type generation and the Vue build passed. An isolated browser run using fixture sessions verified cross-branch reviewer assignment during draft, visibility after branch approval, and access moving immediately after an employee-level override.
