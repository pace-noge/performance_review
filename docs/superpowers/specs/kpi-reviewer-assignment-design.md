# KPI reviewer assignment

Company administrators can manage reviewers from the **Reviewers** section on the KPI detail page once the draft is saved. Reviewer changes are allowed while the KPI is in draft, pending approval, or active. The reviewer workflow applies without an approval request and does not change any branch's approval status.

## Reviewer selection

- A KPI can have one shared reviewer. An assignment can explicitly override the shared reviewer or inherit it.
- Company administrators can choose an active employee from any branch in the same company who has a linked active user and membership. The picker shows employee name and company employee ID.
- Clearing an override restores inheritance. Clearing the shared reviewer leaves inherited assignments unassigned and keeps explicit overrides.
- Removing an employee from a draft removes that employee's reviewer override. Draft edits preserve reviewer choices for employees who remain assigned.
- The form shows each employee's effective reviewer and whether they inherit it. The shared reviewer is optional.

## Visibility

Only the employee's effective reviewer can see that assignment in **KPIs to review**, and only after its branch becomes active. Draft, pending, and rejected assignments stay hidden from reviewers. Changing the effective reviewer removes the previous reviewer's access. Employee and approver views keep their existing access rules.

## Implementation boundaries

KPI owns reviewer selection, inheritance, and assignment visibility. Use a focused application port and PostgreSQL adapter with tenant-qualified references and a reviewer configuration revision that detects concurrent edits. Use explicit HTTP DTOs and regenerate the Vue client. Keep the existing KPI target and approval transactions intact.

Verify shared reviewer inheritance, per-employee override and reset, cross-branch selection, tenant isolation, concurrent edits, preservation across draft edits, and reviewer access before and after branch activation. KPI progress entry and review scoring belong to later workflows.
