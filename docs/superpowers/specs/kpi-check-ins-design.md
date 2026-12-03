# KPI check-ins

## Progress updaters

Each KPI employee assignment has its own progress updater list. The assigned employee starts on the list. Company administrators can remove them, add multiple employees from any branch in the same company, or leave the list empty. Linked active accounts can submit on behalf of their listed employee identity. The server checks the current list on every write. Reviewer designation and approval routing have separate permissions.

Admins manage the list from the saved KPI detail page. Existing and newly created assignments start with their assigned employee on the list. Preserve administrator changes for retained assignees when a draft is edited. Removing an assignee removes their updater configuration. A later re-add starts with the default list.

## Entry and history

An updater can record a check-in once the assignment's branch is active. The form collects a decimal actual, an effective date, and optional notes and evidence link. Record the author and submission timestamp on the server. The assignee and designated reviewer can see the history. Give updaters access to the assignment and history needed to enter a value while they remain on the list. Keep access tenant-scoped.

Save each check-in as a new record. Preserve earlier entries when correcting an actual. Store check-ins against the stable employee assignment and keep the target revision associated with each entry so the context can be reconstructed after a target change.

## Actual calculation

The KPI creator selects one progress mode for all assignments. It is editable in draft and fixed after submission. Existing KPIs default to **Latest value**.

- **Latest value.** Each check-in records the full actual as of its effective date. The entry with the latest effective date determines the current actual. If multiple entries share that date, the most recently recorded entry wins. A backdated entry appears in history and does not displace a later effective date.
- **Accumulate.** Each check-in records a signed change. The current actual is the sum of all effective changes for that assignment. A backdated contribution or negative adjustment updates the total. For example, +12 and +8 total 20. A correction of -2 takes the total to 18 while preserving all three entries.
- Before the first check-in, display **No check-ins**. An actual of zero is displayed as zero.
- Default the effective date to the company-local date. Allow backdated entries within the KPI measurement period. Reject future dates. Allow late submissions after the period ends if their effective date falls within it.
- Both modes show the approved target and current actual. Scoring and whether higher or lower values are better are separate review design decisions.

## Implementation boundaries

Keep updater permissions, check-in validation, and actual calculations in the KPI business module. Define focused application ports, a tenant-scoped PostgreSQL adapter, and explicit HTTP DTOs. Regenerate the Vue client. Test default and overridden updater lists, permission revocation, branch activation, cross-tenant access, effective dates, and correction history.
