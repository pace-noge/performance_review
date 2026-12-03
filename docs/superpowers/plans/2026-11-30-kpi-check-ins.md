# KPI Check-in Implementation Plan

> For agentic workers, use superpowers:executing-plans or superpowers:subagent-driven-development. Mark each checkbox after verification.

**Goal** — Let administrators choose who can record KPI actuals and support dated check-ins in Latest value and Accumulate modes.

**Architecture** — The KPI domain owns the mode, effective-date rules, and actual calculation semantics. Focused application ports expose updater management, check-in writes, and authorized reads. PostgreSQL enforces tenant scope and commits entries with their target context. Axum and Vue use explicit DTOs and the generated TypeScript client.

**Tech stack** — Rust, SQLx, PostgreSQL, Axum, utoipa, Vue, and Vuetify.

[Approved KPI check-in design](../specs/kpi-check-ins-design.md)

## 1. Progress mode and updater configuration

- [x] Add tests for legacy KPIs defaulting to Latest value, draft mode edits, and submitted mode immutability.
- [x] Add a forward migration after `0038_kpi_reviewers.sql`. Add a checked progress mode to `kpis`, defaulting to `latest_value`. Add a tenant-qualified updater list keyed by KPI assignment and updater employee ID. Backfill each existing assignment with its assigned employee.
- [x] Extend `src/domain/kpis.rs`, the draft adapter in `src/infrastructure/kpis.rs`, and its HTTP DTO. Accept omitted progress mode from existing clients as Latest value on creation and preserve the stored mode when an edit omits it.
- [x] Seed the employee updater when a draft assignment is first inserted. Preserve the configured list on roster edits for retained employees. Remove the list with a deleted assignment. Reset to default when an employee is re-added.
- [x] Add an updater configuration application port and PostgreSQL adapter in the KPI module. Permit company-admin reads and replacement lists using a revision per assignment. Resolve candidates within the company across branches. Allow an empty list. Lock the assignment during list replacement so writes can validate against a consistent permission snapshot.
- [x] Verify preservation, removal, re-addition, cross-tenant rejection, and concurrent configuration updates with PostgreSQL tests.

## 2. Check-in writes and actual calculation

- [x] Add shared domain rules in `src/domain/kpi_check_ins.rs` and focused ports in `src/application/kpi_check_ins.rs`. Test both modes, zero, negative contributions, same-day entries, backdating, late entry, and future dates.
- [x] Add a check-in table with tenant-qualified assignment and author references. Store the decimal entry, effective date, server-recorded time, target revision and value, optional note, and optional HTTP or HTTPS evidence URL. Use an ordered server-generated entry sequence to break ties deterministically. Keep entries append-only.
- [x] Implement `PostgresKpiCheckIns` in `src/infrastructure/kpi_check_ins.rs`. Scope each write to the active company membership and its linked employee. Require an active assignment branch and current membership in the updater list. Use the assignment lock to serialize writes against permission and target changes. Validate the date against the measurement period and company-local date in that transaction.
- [x] Query current actual from the latest effective date and recorded order for Latest value, or the sum of entries for Accumulate. Preserve a missing actual separately from zero. Verify that late and backdated entries produce the approved result in each mode.
- [x] Add paginated history and an updater work list. Allow assignees, designated reviewers, and current updaters to read relevant active assignments. Remove delegated access when the updater is removed unless another read permission still applies. Keep approval and reviewer roles independent of check-in write permission.

## 3. API and Vue workspace

- [x] Add explicit routes and DTOs for updater configuration, active assignments an updater can act on, and assignment history and check-in creation. Reuse company session and origin checks. Include mode, approved target, current actual, measurement dates, author, and whether the caller can submit. Verify decimal strings and unique operation IDs.
- [x] Export OpenAPI and regenerate `web/src/api/schema.d.ts`. Add the draft mode selector and an admin **Progress updaters** section to the KPI workspace.
- [x] Link **My KPIs** and **KPIs to review** to the shared assignment history view. Give delegated updaters a way to find assignments they can update. Label entry as **Actual value** or **Change to add** according to the mode. Default the effective date to company-local today and allow the user to pick an in-period date when submitting late.
- [x] Run Rust formatting, the full PostgreSQL regression suite, OpenAPI and client generation checks, and the Vue production build. Use an isolated browser session to verify employee, delegate, reviewer, revoked updater, a backdated latest value, and a negative accumulated correction. Record the results in the handoff.

## Verification

All 77 Rust tests passed. Formatting, the OpenAPI comparison, client regeneration, and the Vue production build passed. An isolated browser run used fixture sessions to check employee and delegated entry, backdated Latest value, a negative Accumulate correction, and reviewer read access after updater permission was removed. Isolated HTTP checks confirmed default updater restoration after removing and re-adding an assignee, stale revision rejection, and cross-tenant candidate rejection. A migration check confirmed existing assignments were backfilled.
