# Move KPI workflows into Goals

## User workflow

Goals becomes the place to view targets, update actuals, and include measurable results in reviews. Company administrators use **Assign to employees** in Goals to create a bulk assignment. They select employees across company branches, define a shared numeric measurement, and can override the target for each employee. The bulk assignment screen tracks recipients and branch outcomes. Each cleared recipient receives one Individual Goal that owns their measurement and progress.

Bulk assignment supports a shared reviewer and employee-level reviewer overrides. Recipients have configurable lists of progress updaters, with the assignee included by default. Existing reviewer and updater permissions carry forward, including explicit removal of the assignee's ability to submit. A reviewer can read an active goal's check-ins and can submit only when permitted by the updater list. Ordinary Goals keep their existing permissions and workflows.

## Branch approval and target changes

At submission, snapshot the assignee branch, the effective policy, the resolved approvers, and each proposed target. Each branch can clear independently. Materialize the linked Individual Goals in the transaction that clears the branch, including when approval is disabled. A rejected or pending branch produces no active employee goal. A retry can use the same bulk-assignment and employee identity to avoid creating duplicates.

Use the recorded assignment branch for subsequent target-change approvals. The current approved target stays effective while a change is pending. Bulk creation and target changes retain distinct policy settings so existing branch overrides can carry over. Existing Goals scoring reads the same goal and actual once per employee and period.

## Measurement compatibility

Use the existing Goals measurement interface where semantics match. Preserve KPI units, decimal values, effective dates, entry authors, evidence, and the target revision at each check-in. Verify Latest value ordering and Accumulate with signed changes against the existing KPI histories. Preserve a missing actual as missing.

Existing KPI targets by themselves give no reliable indication of whether higher or lower is better. For migrated measurements, require an administrator to select any missing scoring direction or baseline before the result can contribute to a numeric review score. Preserve the original value and unit for record keeping and review context before scoring is configured.

## Transition

1. Add a bulk-assignment ID and a tenant-scoped mapping from each legacy KPI assignment to its destination goal. Use the mapping to make preview, migration, and retries repeatable.
2. Provide an admin preview with separate outcomes for active assignments, drafts, pending approvals, rejected branches, and potential overlaps. Treat overlap suggestions as review items for administrators. A confirmed link to an equivalent existing goal must preserve both histories or expose a conflict for resolution.
3. Copy cleared assignments and their audit context before switching reads and writes. Keep pending approvals and pending target changes actionable through the existing workflow until they resolve. Reconcile a final decision before switching the affected assignment. Keep the bulk record and approval history visible for active and rejected branches.
4. Switch each migrated assignment to Goals for progress entry and review selection. Make its legacy KPI record read-only and link to the destination goal. Reconcile counts, effective targets, current actuals, and history before retiring KPI navigation. Keep historical source records for audit and any needed recovery.

## Coding boundaries and verification

Goals owns measurements, check-ins, and progress permissions. Bulk assignment owns roster, branch approval orchestration, and legacy mappings through application ports. Approvals owns routing and decisions. The PostgreSQL adapters preserve tenant scope and atomic branch clearance. The Rust API uses explicit DTOs and the Vue app uses the generated client.

Test separate branch outcomes, concurrent retries, no duplicate review scoring, missing measurement metadata, cleared and pending approvals, reconciled target and actual parity, removed updaters, cross-branch reviewers, and restartable migration. Verify the result in an isolated browser flow before changing production navigation or retiring the legacy write paths.
