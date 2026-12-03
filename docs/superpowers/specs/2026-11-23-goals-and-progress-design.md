# Goals and progress design

The first Goals release tracks outcomes and their progress across a company. Approved outcomes can later be captured in performance reviews. KPI creation and formal reviews remain outside this release.

## Goals, owners, and dates

A goal belongs to one company and has a title, description, type, owner, creator, start date, and end date. The types in ascending order are Individual, Team, Organization, and Company. They classify outcomes and determine alignment order. Team goals require no separate team directory or membership list.

An employee with a linked active user membership can create any goal type and select only themselves as the owner. Company and branch admins can create goals on behalf of eligible employees within their scope. Record the creator separately. Each goal has one owner. Team, Organization, and Company goals can be discovered by other employees in the same company and accept valid cross-owner alignments. Individual goal details are limited to the owner, scoped admins, assigned updaters who need access, and assigned approvers. A parent can show a restricted contribution as a progress percentage without exposing the individual title or details. The owner or an authorized admin can assign an employee as the updater for each measured key result. A delegate can submit a value and note for that result. Edits to the goal, targets, delegation, and alignment require owner or admin access. Record the actual actor for every submission and decision.

Use inclusive start and end dates in the company time zone. A created goal waits for approval when required. An approved goal is Scheduled before the start, Active during the dates, and Ended afterward. New progress submissions require an active goal in its date window. A progress update submitted in the window can complete approval afterward and update final progress. Show pending decisions without replacing the approved state.

## Alignment and progress

A child goal can link to one parent goal or to one rollup key result on a parent goal. The parent must be a higher goal type in the same company, and the child period must fit entirely inside the parent period. Cross-owner links are allowed. A valid link takes effect with the approved goal version and contributes once. Direct alignment adds one contributor alongside the parent's key results. Alignment to a rollup key result contributes through that result. Apply the same rules at each level through Company.

A goal can hold measured key results and rollup key results. A measured result stores its measurement type, baseline and target where applicable, current approved value, and update history. A rollup result averages its eligible child goal progress and updates automatically.

- Number, percentage, rating, and currency support increasing and decreasing targets. Use (current minus baseline) divided by (target minus baseline), bounded to 0–100 percent for the rollup. Show the actual measurement even after it exceeds the target. Validate direction against baseline and target and reject equal values.
- A currency result uses one ISO currency code for baseline, target, and updates. Use decimal values. Currency conversion is outside the calculation because each contributor is converted to a completion percentage first.
- Proposed defaults for the first release are a stated rating range on each rating result, 0–100 for percentage values, a true or false target for boolean results, and on-or-before or on-or-after comparisons for date results. Boolean and date results contribute 100 percent when the reported value meets the target and 0 percent otherwise.
- Average immediate contributors with equal weights at every level. A rollup key result contributes one share after averaging its children. A directly linked goal contributes one share. A goal with no contributors shows progress as unavailable. As a proposed default, exclude scheduled children until their start date, keep ended children in the rollup, and show an active child with no measurable progress as 0 percent. Display that child's own progress as unavailable.

## Approvals

Add independent settings for Create goal, Edit goal, and Update goal progress. Company and branch scopes follow the existing inheritance and override model. A disabled effective switch bypasses its configuration even when previously saved stages exist. Re-enabling can reuse those stages.

Resolve the goal owner's branch at submission and fall back to the company policy when there is no branch override. Record the actual submitter. For a goal creation request use the proposed owner's branch. As a proposed default, evaluate edits against the current approved owner's branch so changing ownership cannot change the policy governing that edit. An employee with no current branch assignment uses the company policy.

Use the shared approval service for stages with all-or-at-least-one decisions. Route to the goal owner, the owner's direct manager, named employees, jobs, or positions as configured. Named employees can cross branches in the same company. Use the current owner as the approver referent even for a delegated updater. If the owner submits an update and the route selects the owner, use the owner's eligible manager. If that fallback cannot resolve, require a policy correction. If any stage has no eligible approvers after excluding the submitter, block submission and surface the configuration issue. Disallow self-approval in all workflows. Snapshot the policy, approvers, and proposed changes on submission. Rejection leaves the approved state intact. An approval that conflicts with a newer approved version requires resubmission. Once a goal ends, freeze its progress except for approvals of progress updates submitted within the period and their resulting rollups. Reject edits or approval completions that would introduce new contributors into an ended goal.

Add an Approval order setting to multi-stage policies at company and branch scope. Existing policies default to In order. Snapshot this setting on submission. In order opens the first stage on submission and opens the next after the current stage passes. In parallel opens every stage on submission and allows decisions in any order. In both modes every stage must pass. For an all-approvers stage, any rejection fails the stage. For an at-least-one stage, one approval passes the stage and all approvers rejecting fails it.

When notification delivery is enabled, enqueue notifications in the same transaction that opens the stage. In order notifies only the newly opened stage. In parallel notifies all eligible approvers at submission, with one notification per recipient for the request even if they appear in multiple stages. Jobs use stable identifiers so retries cannot enqueue duplicate notifications.

## Progress storage approaches

- Calculate the hierarchy on each read. It keeps progress derived from source records but repeats work on lists and Company goal details with hundreds of descendants.
- Cache progress for lists and calculate full details on demand. It speeds up lists and still risks traversing a large subtree to open a high-level goal.
- Store and update calculated progress for goals and rollup key results. Selected to keep both lists and details responsive. It adds write-side coordination and a way to rebuild summaries.

Approved values and alignment links are the source data. Store a derived summary with the contributor count and progress for each goal and rollup key result. Refresh affected items bottom-up after an approved create, edit, progress update, or alignment change. Refresh the old and new ancestor paths after a move. Use transactional updates and deterministic locking so concurrent changes do not lose contributions. As a first-release default, update summaries synchronously and provide a tenant-scoped reconciliation operation. Date boundaries that change contributor eligibility must also refresh summaries through a durable, rerunnable job, with catch-up after downtime. Pending and rejected requests do not change stored progress.

Lists and detail pages read stored summaries. A Company goal detail loads only its immediate contributors, with pagination. Opening an Organization goal, Team goal, or rollup key result loads its own next level. Future performance reviews may capture an immutable score and evidence snapshot.

## Recurring goals and scheduled jobs

On creation, choose Custom, Daily, Monthly, Every 6 months, or Yearly. Custom accepts inclusive start and end dates. Other choices derive the end date from the next period boundary. Repeat is a separate switch. With Repeat off, the selection controls only the first goal's dates.

Use the company time zone and schedule each repeat for H−1, one calendar day before its start. Custom repeats consecutive periods of the same number of days. For month-based periods, calculate boundaries from the original start day. If a month lacks that day, use its last day and resume the original anchor in months that have it. An occurrence ends the day before the next boundary. Show the current and next period in the form.

Store a series separately from occurrences, with the recurrence period, original anchor, future occurrence template, next scheduled date, and enabled state. Create an independent copy of the goal, its owner, key result definitions, baseline and target values, and delegates for each occurrence. Start with fresh progress and preserve previous history. As a first-release default, edits to an occurrence affect that occurrence only. Editing or stopping the series changes future occurrences.

Each occurrence uses the current Create goal policy based on the owner's branch when the worker generates it. Resolve and snapshot the policy and approvers using the usual creation workflow. If the policy is disabled, the occurrence follows its dates immediately. If enabled, the occurrence waits for approval and activates only when approved and within its date window. If the owner or policy cannot be resolved, keep the occurrence blocked and expose the reason for retry. Record the automated actor and retain the originating series owner. Automation does not acquire a company admin role.

If H−1 is missed, create the occurrence as soon as the worker recovers when its period is upcoming or open. Skip ended periods and record them for the admin. Use a database uniqueness constraint on series ID and occurrence start date to ensure retries and concurrent workers cannot create multiple goals for one period.

Retain an existing aligned parent when its period contains the new occurrence. If the parent itself repeats, resolve the matching occurrence and equivalent rollup key result using their series identifiers. When the required parent occurrence has not been created yet, retry the dependent generation rather than linking to an expired parent. If no valid parent can resolve before the end of the period, record the blocked or skipped occurrence with its reason.

## Background job approaches

Use River Core's native Rust client with the existing PostgreSQL database and a separate Rust worker. The compatibility spike verified transactional enqueue and restart recovery with SQLx 0.9. River handles job persistence, delayed execution, retries, and worker coordination. A custom PostgreSQL queue would require the app to own those operations.

The Goals tables retain recurrence rules, occurrence identity and status, and calendar decisions. Save a series change and schedule its next job in the same transaction. Create each occurrence at most once using the database uniqueness constraint on the series and scheduled start date. Reconcile overdue or missing work from the Goals records so catch-up and skip rules apply even after downtime or queue retention. The worker calls application use cases. Schedule date-boundary recalculation jobs separately.

## Acceptance

Verify increase and decrease calculations, each measurement type, owner and delegate access, same-company cross-owner links, skipped levels, and protection against double counting. Verify policy bypass, owner-branch routing, fallback, version conflicts, and an update approved after the period ends. Exercise concurrent updates and moves with hundreds of children, date boundary transitions, rebuilds, and one-level detail queries. Verify H−1 with the company time zone, month-end and leap-year anchors, downtime catch-up and skips, concurrent occurrence creation, dependency on a recurring parent, and policy changes between occurrences.
