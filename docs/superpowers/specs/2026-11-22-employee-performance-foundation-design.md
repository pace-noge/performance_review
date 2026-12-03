# Employee performance review foundation

## Purpose

Build a Rust web app that gives each company its own organizational records and lets it create and assign KPIs with configurable approvals. KPI creation is the first use of a shared approval service.

## Scope

The first release covers companies, branches, organizational units, jobs, positions, reporting lines, employees, user access, company and branch settings, KPI creation, approvals, and reviewer assignment. Formal review cycles, KPI result entry, scorecards, and payroll are outside this milestone. Employee assignments must become usable independently as each branch clears approval.

## Approaches

- Shared approval service inside the Rust app. Company and branch policies, routing, and decisions live in a shared module. This requires more up-front design and allows future workflows to reuse the same service. Selected because the first KPI workflow already needs several routing modes and approval stages.
- KPI-specific approval. Embed the same options directly in the KPI workflow. This reduces first-release implementation work and would require refactoring when a second workflow needs approval.

## Company and access model

Each tenant represents exactly one legal company. A future company group can link multiple company tenants through their stable company IDs. Group membership preserves company-level access and approval boundaries. Group administration and reporting are deferred. Each company can have multiple branches and a hierarchy of organizational units. Branches are policy scopes. Organizational units represent the company structure, and employee reporting lines are explicit. Jobs describe roles, and positions represent seats that employees can occupy. An employee record can exist before it has a login. Store both an app-generated internal employee ID and the employee ID issued by the company. Company-issued IDs are unique within each company, and references use the stable internal ID. A user receives access through a company membership, which can link to an employee record in that company.

Enforce company scope on every read and write, including assignment, reviewer, and approver selection. Provide company administrators and configurable branch-scoped administration for organization records and settings. Employees can see their active assignments. Approvers can see their assigned requests, including cross-branch requests addressed to them. Reviewers can see the assignments they are designated to review. The implementation plan can refine role names and the initial permission matrix.

## Approval settings

Company settings control whether a workflow requires approval. KPI creation is the initial configurable workflow. A branch can inherit the company policy, explicitly disable approval, or supply its own enabled policy. Removing an override restores inheritance.

An enabled policy contains one or more ordered stages. Each stage has one or more approver selectors and requires either all resolved approvers or at least one resolved approver. The same rule applies to every selector type.

- Direct managers are resolved from each employee assigned the KPI in the branch. Deduplicate managers who supervise multiple assigned employees. As a proposed default, allow cross-branch reporting lines in the org chart. A direct-manager selector requires each assigned employee to have an eligible manager in the applicable branch. When a manager belongs to another branch, administrators can route to that person through a named selector.
- Named employees can come from any branch in the same company.
- Job and position selectors match eligible employees in the branch whose assignments are under approval.

Resolve and record the effective policy and approver identities at submission. Keep approval decisions scoped to the applicable branch and stage. An all-approvers stage completes once everyone approves and fails on any rejection. An at-least-one stage completes on the first approval and fails when everyone has rejected. A later stage opens once the previous stage passes.

## KPI creation

An authorized user creates one KPI definition and selects the employees it applies to. Group the submitted assignments by the employees' branches at submission. Create a separate approval request or immediate clearance for each group, using that branch's effective policy regardless of the submitter's branch.

A branch whose approval is disabled activates its assignments immediately. For other branches, assignments activate together when their branch clears its final stage. A rejected branch's assignments stay inactive, and approved branches keep their active assignments. Show the submitter the outcome for each branch so mixed outcomes are visible. As a proposed first-release default, rejection closes that branch request. Reopening or resubmitting a rejected branch under the same KPI is deferred.

The first release should capture a KPI name, description, unit, target, and applicable period. The implementation plan can choose field types and validation. Preserve the submitted KPI and assignment data for the approval record.

## Reviewer assignment

Reviewer assignment is a separate workflow from KPI creation and approval. For a given KPI, authorized staff can use a shared reviewer for its employee assignments and set individual reviewer overrides. Reviewer responsibility is independent of approval responsibility. Reviewer assignment itself does not require approval in this milestone.

## Proposed defaults and implementation decisions

- Store branch, position, and direct manager in an effective-dated work assignment linked to the employee's stable internal ID. Each employee has at most one current work assignment. Use it for new KPI submissions and preserve submitted branch and approver snapshots when work assignments change.
- Validate every enabled branch route before accepting a submission. If a selector resolves to nobody eligible to approve, report the branch and selector so the submitter or administrator can correct it. Keep the KPI in draft so it can be retried.
- Treat a recorded decision as final for that stage. Persist decisions and assignment activation atomically, and make repeated submissions and decisions safe to retry.
- Use one Rust backend API with a relational database and a separately built browser UI. The API owns authorization and workflow rules. The browser consumes JSON DTOs. The UI framework is selected separately.

## Acceptance scenarios

- A user with access to one company cannot read or assign employees, KPIs, reviewers, or approvers from another company.
- A single KPI submission spans three branches. One inherits its company policy, one disables approval, and one uses its own stages. Each branch activates independently, and rejecting one branch leaves the others intact.
- A named approver in a different branch can act on the assigned request. Job and position selectors resolve only within the applicable branch.
- A branch with employees reporting to two managers resolves both managers once. An at-least-one stage advances on either approval, while an all-approvers stage requires both.
- A direct-manager rule with an out-of-branch manager fails route validation. A policy using that manager as a named approver can route to them.
- A transfer preserves the employee ID and previous work assignment. New KPI submissions use the new branch and manager, while earlier submissions retain their original routing.
- A policy change after submission does not change the active request. A new request picks up the updated policy.
- An authorized user can designate one reviewer for a KPI's assignments and override the reviewer for an individual employee.
