# KPI creation and target overrides

## First release

An authorized company administrator creates a draft with a name, description, unit, numeric default target, and start and end dates. The administrator selects employees from any branch in the company. Each selected employee inherits the default target and can receive an explicit target override. The creation form shows the effective target and groups selected employees by branch so the administrator can check the scope before submitting.

Each employee must have an eligible current work assignment at submission. The assignment record uses the stable internal employee ID. The UI can show the employee's company-specific ID to help administrators distinguish similar names.

## Submission and approval

Submitting groups assignments by the employee's current branch. Validate the effective policy and resolve eligible approvers for every branch before committing. If a branch has invalid routing, leave the KPI in draft and identify the affected branch and selector.

A branch can inherit company settings, disable approval, or use its own policy. Preserve configured stage ordering and all-or-at-least-one voting. Resolve direct managers from the employees in that branch and deduplicate them. Job and position selectors resolve within the applicable branch. A named approver can belong to another branch in the same company. Snapshot the assignment scope, effective targets, policy, and resolved approvers at submission.

Clear branches with approval disabled during submission. Other branches clear independently on final approval. Rejection leaves the rejected branch's assignments inactive. The KPI detail screen shows each branch's status and the effective targets visible to the viewer.

## Changes after activation

Changing or removing an override on an active assignment creates a proposed target revision. Evaluate the branch's current effective policy for the new request and show both the active and proposed targets. Use the assignment's recorded branch for this revision because that branch owns the active assignment. An employee transfer leaves the assignment and its history intact. New KPI assignments use the employee's current branch.

The approved target remains effective while a revision is pending or after a rejection. Final approval applies the proposed target and records the decision in one transaction. If approval is disabled, apply the revision and record its history immediately. Removing an override restores the submitted default target. Permit one pending revision per assignment and reject stale revisions. Keep the submitted default fixed after submission so a default edit cannot silently change already approved targets.

## Ownership and data flow

- KPI owns definitions, employee assignments, effective targets, target revisions, and activation rules.
- Approvals owns policy resolution, reviewer eligibility for approval, voting, and stage progression. KPI creation and active target changes have separate configurable workflow policies, with branch overrides available for each.
- PostgreSQL adapters enforce tenant-scoped references, unique assignments, and revision checks. The approval decision and the resulting KPI state change commit together.
- The Rust API uses explicit HTTP DTOs and maps them to application commands and results. Domain and application code stay independent of Axum and SQLx. The Vue client uses generated API types.
- Reviewer designation remains a separate workflow with a shared reviewer and optional employee-level overrides. KPI check-ins and inclusion in review scoring are later work.

## Acceptance checks

- Inherited targets and explicit overrides appear in the correct branch request.
- A multi-branch submission can have immediate clearance, pending approval, and rejection without changing another branch's assignments.
- Named cross-branch approvers can act on requests addressed to them. Other tenants cannot see or act on the data.
- Approving an override revision replaces the effective target once. Rejection, stale decisions, and retries preserve the active target and history.
- Removing an override restores the default under the same approval rules.
