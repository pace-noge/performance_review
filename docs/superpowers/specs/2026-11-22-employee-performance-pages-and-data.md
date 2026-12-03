# Employee performance foundation pages and data

This supplements the [approved foundation design](2026-11-22-employee-performance-foundation-design.md). The proposed first release has 14 distinct screens. Tabs, inline editors, and parameterized instances of the same screen count once.

## Pages

| # | Screen | What users do there |
|---|---|---|
| 1 | Sign in | Authenticate and establish a session. |
| 2 | Select company | Choose an authorized company or use the company switcher. A single membership can go straight to the company. |
| 3 | Branches | List, create, and edit company branches. |
| 4 | Organization structure | Manage organizational units, jobs, and positions in three tabs. |
| 5 | Employees | Search and filter employees by branch, unit, job, position, or manager. |
| 6 | Employee record | Create or edit an employee, manage their work assignment, and view assignment history. |
| 7 | Users and access | Invite users, link them to employee records, and grant company or branch access. |
| 8 | Settings | Manage company policies and branch overrides in one screen. Select a workflow and edit stage order, approvers, and the all-or-at-least-one rule. |
| 9 | KPIs | Browse authorized KPIs with views for created KPIs, My KPIs, and assignments to review. |
| 10 | KPI form | Create or edit a draft, select employees across branches, and submit. |
| 11 | KPI detail | See submitted KPI data, assignment and approval status by branch, and the reviewer assignment tab. Set a shared reviewer and employee-specific overrides there. |
| 12 | Approval inbox | List requests awaiting the signed-in employee's decision and show their decision history. |
| 13 | Approval detail | Inspect the relevant branch's submitted assignments and stage history, then approve or reject when eligible. |
| 14 | Overview | Show company or branch admins active employee and position counts and the workforce breakdown by branch. |

Provision the first company and company admin through an operator setup step. The page count assumes no public self-service company signup. Settings and directory pages are shared across authorized company and branch scopes.

## Company and group boundaries

Each tenant represents exactly one legal company. Branches belong to that company. The data model uses stable company IDs so a future Company Group feature can link existing companies without moving employee, branch, or KPI records.

A future group can have its own ID and name, with a separate group membership record linking it to each company. Joining a group grants no access by itself. Any group reporting or administration will need explicit permissions. Approval routing continues to use the applicable branch and company policy. Named cross-branch approvers come from the same company.

The foundation includes company details on the Settings screen and defers group administration. The proposed company profile fields are display name, legal name, company code, default time zone, and status.

## Logical data structure

Each row below represents a logical relational record. Company-owned records carry a company ID. Foreign keys between company-owned rows must agree on that ID, including manager and reviewer references. A login grants no company access without an active membership.

| Record | Key fields and relationships |
|---|---|
| Company | ID, display name, legal name, company code, default time zone, status. Owns branches, organization records, memberships, policies, and KPIs. |
| Branch | ID, company ID, name, status. |
| Organizational unit | ID, company ID, name, optional parent unit ID. Units form a company hierarchy. |
| Job | ID, company ID, title. One job can have many positions. |
| Position | ID, company ID, branch ID, unit ID, job ID, title, status. A position represents a seat. |
| Employee | Internal ID (app-generated UUID), company ID, company-issued employee ID (required text), name, status. |
| Work assignment | ID, company ID, internal employee ID, branch ID, optional position ID, optional direct manager internal employee ID, effective start date, optional effective end date. Job and unit are available through position. A position must belong to the assignment's branch. |
| User | ID, login identity, status. Can have memberships in multiple companies. |
| Company membership | ID, company ID, user ID, optional employee ID, status. At most one membership per user and company, and at most one such link per employee. Invited memberships may be pending. |
| Access grant | Membership ID, role, optional branch ID. A company grant has company scope and a branch grant has the specified branch scope. |
| Approval policy | ID, company ID, optional branch ID, workflow type, enabled flag. One company default and at most one override per branch per workflow. A missing branch row means inherit. |
| Policy stage | ID, policy ID, sequence, completion rule (all or at least one). |
| Policy selector | Stage ID, selector type, optional named employee, job, or position reference. Direct-manager selectors require no referenced employee. |
| KPI | ID, company ID, creator membership ID, name, description, unit, target, period start and end, draft or submitted state, optional shared reviewer employee ID. KPI content is fixed on submission. |
| KPI branch group | ID, KPI ID, branch ID at submission, outcome (pending, cleared, or rejected). One group per KPI and affected branch. |
| KPI assignment | ID, KPI ID, employee ID, branch group ID after submission, optional reviewer override employee ID. One assignment per KPI and employee. An assignment is active when its group is cleared. |
| Approval request | ID, workflow type, company ID, branch ID, frozen effective policy, state. A KPI branch group with approvals enabled links to one request. |
| Request stage | ID, request ID, sequence, frozen completion rule, state. |
| Request approver | Request stage ID, resolved employee ID, optional decision, decision timestamp, actor membership ID, optional comment. One row per distinct approver per stage. |

The employee's internal ID is the stable primary key. Manager links, memberships, KPI assignments, reviewer links, and approval records reference it. Store the company-issued ID as `company_employee_id` with a unique constraint on `(company_id, company_employee_id)`. It can contain letters or leading zeroes, and two companies can use the same value. Show it on the employee record and make it searchable in the employee directory. An authorized correction to that value preserves links through the internal ID.

An employee can have many work assignments over time. Effective periods for the same employee cannot overlap. Use an inclusive start date and exclusive end date, evaluated in the company time zone. An employee can exist without a current work assignment. When a branch, position, or manager changes, close the old period and create its replacement in one transaction. The manager link points to the manager's stable employee ID.

The shared service owns approval requests, stages, and decisions. The KPI module links each branch group to its approval request and activates assignments by clearing the group. Future workflows can use the same service with their own link to a request.

## Data flow

1. **Set up the tenant.** An operator provisions a company and initial admin. The admin creates branches and jobs, builds the unit hierarchy, defines positions, and adds employee records and their initial work assignments. Users can be invited and linked to employee records as needed. The app checks company membership and the applicable permission on every action.
2. **Configure approval.** The admin saves a company default for KPI creation. A branch admin with settings access can inherit, disable, or configure an independent branch policy. The proposed initial company default is approval off.
3. **Create and submit a KPI.** An authorized creator saves a draft and selects employees. On submission, the server checks company and branch access, requires a current work assignment for each selected employee, groups KPI assignments by the branches on those records, and resolves the effective policy and approvers for every enabled group. Resolving named employees can cross branches within the company. Jobs, positions, and direct-manager routing use current work assignments within the applicable branch. Transfers and manager changes affect future submissions. Submitted groups and approver lists retain the values captured at submission. Resolved approvers need an active employee record and linked active membership so they can act. Invalid routes leave the entire submission in draft. A valid submission records the groups, frozen rules, and approvers in one transaction. Groups with approval off clear immediately. Enabled groups open their first stage.
4. **Process a branch decision.** The approver opens an assigned request and can act only on its current stage. The service records each decision once. An all stage passes when everyone approves and fails on the first rejection. An at-least-one stage passes on the first approval and fails when everyone rejects. A passing intermediate stage opens the next one. A final pass clears the branch group and activates its assignments in the same transaction. Rejection closes that branch group and leaves the other branches independent.
5. **Assign reviewers.** Authorized staff use KPI detail to set a shared reviewer, individual reviewers, or both. The individual override takes precedence. Reviewers are selected within the KPI's company. This action leaves approval routing and results intact. Employees and reviewers see active assignments through their respective KPI views.

### Example

A KPI covers two Jakarta employees and one Surabaya employee. Jakarta inherits an enabled policy with a single at-least-one direct-manager stage. Surabaya disables approval. When the creator submits, Surabaya's assignment becomes active and Jakarta's two assignments remain pending. If either of Jakarta's eligible managers approves, both Jakarta assignments become active. An authorized user can then set one shared reviewer and override it for one employee.

## Implementation sequence

1. Company access and organization records.
2. Company and branch workflow settings and the shared approval service.
3. KPI drafts, branch grouping, submission, and independent activation.
4. Approval inbox and detail, reviewer assignment, and end-to-end verification.

The proposed count, operator provisioning, initial approval setting, and record layout are the defaults for review before writing implementation tasks.
