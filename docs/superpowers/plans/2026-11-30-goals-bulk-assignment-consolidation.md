# Goals Bulk Assignment and KPI Consolidation Implementation Plan

> For agentic workers, use superpowers:executing-plans or superpowers:subagent-driven-development. Mark each slice after verification.

**Goal** — Make Goals the single place employees record measurable progress and Reviews reads results. Preserve bulk assignment, independent branch approval, and existing KPI history.

**Architecture** — Goals owns the employee goal, measurement, progress, and scoring eligibility. Bulk assignment owns the roster, branch outcomes, defaults, and rollout mappings. Approvals owns policy resolution and decisions. PostgreSQL commits branch clearance and goal creation in the same transaction; Rust application ports and explicit HTTP DTOs expose the workflows.

**Tech stack** — Rust, SQLx, PostgreSQL, Axum, utoipa, Vue, Vuetify, and the generated TypeScript client.

[Approved consolidation design](../specs/goals-bulk-assignment-consolidation-design.md)

## 1. Goal capabilities and bulk drafts

- [ ] Capture regression fixtures for ordinary Goals, KPI latest and accumulated values, missing actuals, historical targets, and cross-branch reviewer and updater visibility.
- [x] Add `src/domain/goal_assignments.rs`, focused ports in `src/application/goal_assignments.rs`, and `src/infrastructure/goal_assignments.rs`. Add forward migrations after `0039_kpi_check_ins.sql` for tenant-qualified bulk records and recipients. Use unique bulk and employee keys and optimistic draft revisions.
- [x] Represent a shared numeric measurement and per-employee target overrides using Goals validation. Preserve existing ordinary goal behavior. Support a reviewer and updater configuration per recipient, including an explicitly empty updater list.
- [ ] Expose activation and approval status as part of branch clearance.
- [x] Cover role restrictions, tenant isolation, roster changes, exact decimal persistence, and stale draft revisions. HTTP decimal strings will be verified with the DTOs in slice 4.

## 2. Branch clearance and target revisions

- [x] Reuse the effective-policy and approver resolution interfaces. Preserve the existing KPI creation and target-change settings keys during coexistence so company defaults and branch overrides carry over once.
- [x] Resolve current roster branches and validate every route before accepting submission. Snapshot approvers, stages, and targets. Commit immediate clearances and their linked Individual Goals together.
- [x] On final approval, call the Goals-owned write path inside the decision transaction. Use the unique recipient key to prevent duplicate materialization. Keep rejected and pending recipients inactive.
- [x] Route active recipient target revisions through the recorded branch and existing target-change policy. Update the linked goal and audit history in the final decision transaction. Test ordered and parallel stages, all and any voting, branch bypass, rejection, retries, transfers, and stale revisions.

## 3. Legacy mapping and reconciliation

- [x] Add tenant-qualified mapping keys for each legacy KPI assignment and source check-in. Retain references to legacy approval and target history. Add an admin preview grouped by draft, cleared, pending, rejected, and overlap candidates. Preview is read-only.
- [x] Import cleared assignments to new Individual Goals. Require explicit confirmation for suggested overlaps and make retries return the existing link.
- [x] Link an explicitly selected existing Goal after verifying owner, company, period, and measurement compatibility. Flag existing Goal progress for manual resolution to avoid counting the same actual twice.
- [x] Preserve decimal units and values, effective and recorded dates, authors, evidence, target revisions, reviewer and updater permissions, and latest-versus-accumulate semantics. Carry unconfigured direction or baseline as an explicit scoring-ineligible state. Keep the actual visible and exclude it from numeric rollups and reviews until configured.
- [x] Accept optional scoring direction and baseline when creating a Goal from a cleared KPI assignment. Validate against the legacy target, progress mode, and historical values.
- [x] Let authorized updaters record new actuals from the Goals update screen, including for tracking-only imports. Keep the existing Goals progress approvals and legacy calculation mode.
- [x] Add the administrator-only backend operation for configuring scoring after an unscored import while retaining the saved check-in history.
- [ ] Keep existing pending approval and target requests actionable. Finalize and reconcile them before switching the affected records. Coordinate copying, reconciliation, and legacy write protection so a check-in or approval cannot be lost between those steps.
- [x] Run the migration and retry in an isolated browser against PostgreSQL. Verify one destination per source, matching targets and actuals, original check-in history, and the link from read-only KPI history to the Goal. Verify that a pending assignment remains unconverted.
- [ ] Verify continued writes on unconverted assignments and final reconciliation after pending decisions.

## 4. Goals UI and cutover

- [x] Add explicit migration preview, cleared assignment import, and scoring DTOs and routes for company administrators.
- [x] Add explicit bulk draft create, detail, update, submit, and recipient outcome DTOs and routes.
- [x] Add paginated batch discovery for company administrators.
- [x] Expose bulk Goal approval inbox and decision endpoints for branch and target requests.
- [x] Extend the existing approval inbox UI with bulk Goal requests and branch review details. Keep old contracts during coexistence and verify unique OpenAPI operation IDs.
- [x] Expose target revision submission and the current target, Goal version, and pending revision in recipient outcomes.
- [x] Allow company admins to select multiple employees in the existing **Create goal** Owner field, with shared alignment, branch outcome tracking, target overrides, and reviewer and updater controls. Use the existing Goals detail and progress screens for linked goals.
- [x] Provide a company administrator migration screen for preview, explicit destination choice, overlap confirmation, and scoring configuration.
- [x] Let company administrators assign an imported Goal to an active Goal Cycle covering its period while preserving its measurement and check-ins.
- [x] Let admins select an optional Goal Cycle on a bulk draft and carry it into each Goal when its branch clears.
- [x] Let admins assign a Goal Cycle to existing open bulk Goals.
- [x] Verify that cycle reporting lists each bulk Goal once and that Review Cycles snapshot and score the reviewed employee’s linked Goals once.
- [x] Verify revoked updater access on an Individual Goal across list, detail, and progress entry.
- [x] Verify a bulk assignment with mixed branch approvals, mixed targets, and delegated progress in an isolated browser.
- [x] Verify the released weighted review result in an isolated browser using the PostgreSQL integration fixture.
- [x] Retire KPI navigation for the new service and link converted legacy records to their Goals. Preserve source and audit records. Record the verified handoff before making deployment changes.
