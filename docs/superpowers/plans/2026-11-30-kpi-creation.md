# KPI Creation Implementation Plan

> For agentic workers, use superpowers:executing-plans or superpowers:subagent-driven-development. Track each verified slice with its checkbox.

**Goal** — Create and assign a KPI across branches, clear each branch independently, and preserve the approved target while an employee override awaits approval.

**Architecture** — KPI owns assignments and effective targets. Approvals owns routing and decisions. Compose both through application ports and commit decisions and KPI side effects in the same PostgreSQL transaction.

**Tech stack** — Rust, PostgreSQL, SQLx, Axum, utoipa, Vue, Vuetify, and the generated TypeScript client.

Approved design: [KPI creation and target overrides](../specs/kpi-creation-design.md).

## File ownership

- Add `src/domain/kpis.rs` for draft validation and effective targets, `src/application/kpis.rs` for use cases and ports, and `src/infrastructure/kpis.rs` for the PostgreSQL adapter.
- Add forward-only migrations after `0033_review_notification_delivery.sql`. Use company-qualified foreign keys and unique keys for KPI, assignment, and revision references. Leave existing goal approval records and contracts intact.
- Extend `src/application/approvals.rs` and its PostgreSQL adapter where KPI routing and voting reuse shared policy machinery. Keep KPI mutations in the KPI adapter and put shared transaction coordination behind a focused port.
- Add KPI HTTP DTOs and handlers in `src/presentation/http/kpis.rs`. Wire routes and dependencies through the existing HTTP composition modules.
- Add KPI views under `web/src/kpis/`. Use the app's Vuetify conventions, role-aware navigation, and generated client. Extend Settings for the target-change policy.
- Add `tests/kpis.rs` for PostgreSQL-backed workflows. Extend `tests/http.rs` for public contract assertions.

## Task 1. Draft, assignment, and target model

- [x] Add tests for decimal target inheritance, explicit overrides including zero, duplicate assignees, blank required fields, reversed dates, and foreign-company employees.
- [x] Create draft and assignment records. Store nullable overrides separately from the shared default. Persist revision numbers for optimistic updates, and use internal employee IDs as references.
- [x] Implement company-admin draft create, edit, and read use cases. Validate scope when saving and recheck employee eligibility at submission. Return stale revisions as conflicts.
- [x] Run KPI and workforce tests before adding submission or approval.

## Task 2. Branch submission and approval

- [ ] Add integration cases for inherited, disabled, and overridden branch policies in the same KPI, plus invalid routing that leaves the whole KPI in draft.
- [x] Resolve current work assignments using the company-local date, group by branch, and snapshot employee IDs, branches, effective targets, resolved voters, and stage policy. Validate every enabled route before commit.
- [x] Reuse shared approval rules for ordered and parallel stages and all-or-at-least-one voting. Use named same-company approvers across branches. Scope job and position selectors to the applicable branch and deduplicate eligible direct managers.
- [x] Commit submission with all branch requests and immediate clearances.
- [x] Commit a final vote with activation or rejection of that branch only. Verify concurrent duplicate votes and branch isolation.
- [x] Verify an explicit branch policy in the browser and recorded-branch routing after a transfer in PostgreSQL.
- [x] Provide an authorized application read with the targets and stages for each branch request. Publish the HTTP endpoint and request views in Task 4.

## Task 3. Active target revisions

- [x] Add a separate KPI target-change workflow to company settings and branch overrides. Inspect the current workflow storage constraints and update only those that govern the settings policy.
- [x] Add tests for setting and removing overrides, stale writes, simultaneous proposals, disabled approval, rejection, and approval after an employee transfer.
- [x] Permit one pending revision per assignment. Snapshot the previous and proposed effective targets and route using the assignment's recorded branch and its current policy. An approval-disabled change applies in the submission transaction.
- [x] Add authorized target revision reads and decisions. Apply approved values and history atomically.
- [x] Verify repeated decisions do not apply a revision twice and that an active target remains visible during pending and rejected changes.

## Task 4. API and UI

- [x] Publish tenant-scoped endpoints for draft create, edit, list, detail, submit, target change, and approval read and decision by ID. Verify status codes, decimal strings, and unique KPI operation IDs in the HTTP contract.
- [x] Add read projections for submitted branch outcomes and target revisions, the approver inbox, and employees’ own active assignments. Verify repository visibility and generated contracts.
- [x] Verify authenticated HTTP visibility in the isolated browser workflow.
- [x] Export OpenAPI and regenerate the client. Add a role-aware KPI menu, draft form, employee picker with branch grouping and company employee IDs, branch outcome view, and target revision action. Show assigned employees their active effective targets.
- [x] Add KPI approval views with branch, stage, and relevant targets. Add the target-change policy to settings. Keep reviewer designation as a separate workflow.
- [x] Run Rust formatting and the full suite against PostgreSQL, check generated files, and build Vue. In an isolated browser session, verify mixed branch outcomes and an active target changing only after approval. Record the results in the handoff.

## Verification

All 75 Rust tests passed, including PostgreSQL integration tests. Formatting, the OpenAPI comparison, client generation, and the Vue production build passed. An isolated browser test used fixture sessions for an administrator, an approver, and an employee. It verified a KPI with one branch pending and one immediately active, branch approval, employee visibility, and a target that stayed at 100 while a change to 120 was pending and changed only after approval.
