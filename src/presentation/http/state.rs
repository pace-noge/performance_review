use sqlx::PgPool;

use crate::{
    application::{
        access::{AccessPorts, CompanyDirectory},
        invitations::InvitationRepository,
        sessions::{SessionRepository, SignInIdentity},
    },
    infrastructure::{
        PostgresApprovals, PostgresBranches, PostgresEmployees, PostgresGoals, PostgresInvitations,
        PostgresMemberships, PostgresOnboarding, PostgresOrganization, PostgresReviewReviewerSetup,
        PostgresReviewTemplates, PostgresSettings, access::PostgresAccess,
        goal_cycles::PostgresGoalCycles, goal_reports::PostgresGoalReports,
        kpi_approvals::PostgresKpiApprovals, kpi_check_ins::PostgresKpiCheckIns,
        kpi_reviewers::PostgresKpiReviewers, kpi_targets::PostgresKpiTargets,
        kpi_workspace::PostgresKpiWorkspace, kpis::PostgresKpis,
        legacy_kpi_migration::PostgresLegacyKpiMigration, oidc::Oidc,
        review_cycles::PostgresReviewCycles, review_period_series::PostgresReviewPeriodSeries,
        review_releases::PostgresReviewReleases, review_tasks::PostgresReviewTasks,
        sessions::SessionStore,
    },
};

pub struct AuthState {
    pub oidc: Oidc,
    pub ui_origin: String,
    pub secure_cookies: bool,
    access: PostgresAccess,
    branches: PostgresBranches,
    employees: PostgresEmployees,
    organization: PostgresOrganization,
    settings: PostgresSettings,
    memberships: PostgresMemberships,
    invitations: PostgresInvitations,
    onboarding: PostgresOnboarding,
    goals: PostgresGoals,
    goal_assignment_targets:
        crate::infrastructure::goal_assignment_targets::PostgresGoalAssignmentTargets,
    goal_assignments: crate::infrastructure::goal_assignments::PostgresGoalAssignments,
    kpis: PostgresKpis,
    legacy_kpi_migration: PostgresLegacyKpiMigration,
    kpi_check_ins: PostgresKpiCheckIns,
    kpi_approvals: PostgresKpiApprovals,
    kpi_targets: PostgresKpiTargets,
    kpi_workspace: PostgresKpiWorkspace,
    kpi_reviewers: PostgresKpiReviewers,
    goal_cycles: PostgresGoalCycles,
    goal_reports: PostgresGoalReports,
    approvals: PostgresApprovals,
    review_templates: PostgresReviewTemplates,
    review_cycles: PostgresReviewCycles,
    review_series: PostgresReviewPeriodSeries,
    reviewer_setup: PostgresReviewReviewerSetup,
    review_tasks: PostgresReviewTasks,
    review_releases: PostgresReviewReleases,
    sessions: SessionStore,
    delivery: Option<OnboardingDelivery>,
}

struct OnboardingDelivery {
    provider: crate::infrastructure::keycloak_admin::KeycloakAdmin,
    mail: crate::infrastructure::invitation_mail::SmtpInvitationMail,
}

impl AuthState {
    pub(super) fn goal_assignment_targets(
        &self,
    ) -> &impl crate::application::goal_assignments::BulkGoalTargetRepository {
        &self.goal_assignment_targets
    }

    pub(super) fn goal_assignments(
        &self,
    ) -> &(
         impl crate::application::goal_assignments::BulkGoalDraftRepository
         + crate::application::goal_assignments::BulkGoalSubmissionRepository
         + crate::application::goal_assignments::BulkGoalOutcomeRepository
         + crate::application::goal_assignments::BulkGoalCycleRepository
         + crate::application::goal_assignments::BulkGoalBatchListRepository
         + crate::application::goal_assignments::BulkGoalInboxRepository
         + crate::application::goal_assignments::BulkGoalBranchApprovalReader
         + crate::application::goal_assignments::BulkGoalDecisionRepository
     ) {
        &self.goal_assignments
    }

    pub(super) fn legacy_kpi_migration(
        &self,
    ) -> &(
         impl crate::application::legacy_kpi_migration::LegacyKpiPreviewRepository
         + crate::application::legacy_kpi_migration::LegacyKpiImportRepository
         + crate::application::legacy_kpi_migration::LegacyKpiScoringRepository
         + crate::application::legacy_kpi_migration::LegacyKpiCycleRepository
     ) {
        &self.legacy_kpi_migration
    }

    pub(super) fn kpi_check_ins(
        &self,
    ) -> &(
         impl crate::application::kpi_check_ins::KpiCheckInRepository
         + crate::application::kpi_check_ins::KpiUpdaterRepository
     ) {
        &self.kpi_check_ins
    }

    pub(super) fn kpi_reviewers(
        &self,
    ) -> &impl crate::application::kpi_reviewers::KpiReviewerRepository {
        &self.kpi_reviewers
    }

    pub(super) fn kpi_workspace(&self) -> &impl crate::application::kpis::KpiWorkspaceReader {
        &self.kpi_workspace
    }

    pub(super) fn kpis(
        &self,
    ) -> &(
         impl crate::application::kpis::KpiDraftRepository
         + crate::application::kpis::KpiSubmissionRepository
     ) {
        &self.kpis
    }

    pub(super) fn kpi_approvals(
        &self,
    ) -> &impl crate::application::kpis::KpiBranchApprovalRepository {
        &self.kpi_approvals
    }

    pub(super) fn kpi_targets(
        &self,
    ) -> &(
         impl crate::application::kpis::KpiTargetRepository
         + crate::application::kpis::KpiTargetApprovalRepository
     ) {
        &self.kpi_targets
    }
    pub(super) fn sessions(&self) -> &impl SessionRepository {
        &self.sessions
    }

    pub(super) fn company_access(&self) -> &impl AccessPorts {
        &self.access
    }

    pub(super) fn company_directory(&self) -> &impl CompanyDirectory {
        &self.access
    }

    pub(super) fn legacy_invitations(&self) -> &impl InvitationRepository {
        &self.invitations
    }

    pub(super) fn sign_in_identity(&self) -> &impl SignInIdentity {
        &self.access
    }

    pub(super) fn branch_reads(&self) -> &impl crate::application::branches::BranchReader {
        &self.branches
    }

    pub(super) fn branch_writes(&self) -> &impl crate::application::branches::BranchWriter {
        &self.branches
    }

    pub(super) fn employee_directory(
        &self,
    ) -> &impl crate::application::employees::EmployeeDirectory {
        &self.employees
    }

    pub(super) fn employee_writes(&self) -> &impl crate::application::employees::EmployeeWriter {
        &self.employees
    }

    pub(super) fn organization_directory(
        &self,
    ) -> &impl crate::application::organization::OrganizationDirectory {
        &self.organization
    }

    pub(super) fn organization_writes(
        &self,
    ) -> &impl crate::application::organization::OrganizationWriter {
        &self.organization
    }

    pub(super) fn membership_reads(&self) -> &impl crate::application::users::MembershipReader {
        &self.memberships
    }

    pub(super) fn membership_writes(&self) -> &impl crate::application::users::MembershipWriter {
        &self.memberships
    }

    pub(super) fn settings_reads(&self) -> &impl crate::application::settings::SettingsReader {
        &self.settings
    }

    pub(super) fn settings_writes(&self) -> &impl crate::application::settings::SettingsWriter {
        &self.settings
    }

    pub(super) fn goal_reads(&self) -> &impl crate::application::goals::GoalReadRepository {
        &self.goals
    }

    pub(super) fn goal_reports(&self) -> &impl crate::application::goal_reports::GoalReportReader {
        &self.goal_reports
    }

    pub(super) fn goal_workbook(
        &self,
    ) -> &impl crate::application::goal_reports::GoalWorkbookRenderer {
        &crate::infrastructure::goal_report_workbook::XlsxGoalWorkbook
    }

    pub(super) fn goal_writes(&self) -> &impl crate::application::goals::GoalWriteRepository {
        &self.goals
    }

    pub(super) fn approval_requests(
        &self,
    ) -> &impl crate::application::approvals::ApprovalRequestReader {
        &self.approvals
    }

    pub(super) fn goal_proposals(
        &self,
    ) -> &impl crate::application::approvals::GoalProposalRepository {
        &self.approvals
    }

    pub(super) fn progress_approvals(
        &self,
    ) -> &impl crate::application::approvals::ProgressApprovalRepository {
        &self.approvals
    }

    pub(super) fn approval_decisions(
        &self,
    ) -> &impl crate::application::approvals::ApprovalDecisionRepository {
        &self.approvals
    }

    pub(super) fn goal_cycle_series(
        &self,
    ) -> &impl crate::application::goal_cycle_series::GoalCycleSeriesRepository {
        &self.goal_cycles
    }

    pub(super) fn review_templates(
        &self,
    ) -> &impl crate::application::review_templates::ReviewTemplatesRepository {
        &self.review_templates
    }

    pub(super) fn review_releases(
        &self,
    ) -> &impl crate::application::review_releases::ReviewReleasesRepository {
        &self.review_releases
    }

    pub(super) fn review_tasks(
        &self,
    ) -> &impl crate::application::review_tasks::ReviewTasksRepository {
        &self.review_tasks
    }

    pub(super) fn reviewer_setup(
        &self,
    ) -> &impl crate::application::review_reviewer_setup::ReviewReviewerSetupRepository {
        &self.reviewer_setup
    }

    pub(super) fn review_drafts(
        &self,
    ) -> &impl crate::application::review_cycles::ReviewCyclesRepository {
        &self.review_cycles
    }

    pub(super) fn review_series(
        &self,
    ) -> &impl crate::application::review_period_series::ReviewPeriodSeriesRepository {
        &self.review_series
    }

    pub(super) fn onboarding_repository(
        &self,
    ) -> &impl crate::application::onboarding::OnboardingRepository {
        &self.onboarding
    }

    pub(super) fn email_invitations(
        &self,
    ) -> &impl crate::application::invitations::EmailInvitationRepository {
        &self.invitations
    }

    pub(super) fn onboarding_delivery(
        &self,
    ) -> Option<(
        &impl crate::application::onboarding::AccountProvider,
        &impl crate::application::onboarding::InvitationMail,
    )> {
        self.delivery
            .as_ref()
            .map(|config| (&config.provider, &config.mail))
    }

    pub fn new(pool: PgPool, oidc: Oidc, ui_origin: String, secure_cookies: bool) -> Self {
        Self {
            oidc,
            ui_origin,
            secure_cookies,
            access: PostgresAccess::new(pool.clone()),
            branches: PostgresBranches::new(pool.clone()),
            employees: PostgresEmployees::new(pool.clone()),
            organization: PostgresOrganization::new(pool.clone()),
            settings: PostgresSettings::new(pool.clone()),
            memberships: PostgresMemberships::new(pool.clone()),
            invitations: PostgresInvitations::new(pool.clone()),
            onboarding: PostgresOnboarding::new(pool.clone()),
            goals: PostgresGoals::new(pool.clone()),
            goal_assignment_targets:
                crate::infrastructure::goal_assignment_targets::PostgresGoalAssignmentTargets::new(
                    pool.clone(),
                ),
            goal_assignments: crate::infrastructure::goal_assignments::PostgresGoalAssignments::new(
                pool.clone(),
            ),
            kpis: PostgresKpis::new(pool.clone()),
            legacy_kpi_migration: PostgresLegacyKpiMigration::new(pool.clone()),
            kpi_check_ins: PostgresKpiCheckIns::new(pool.clone()),
            kpi_approvals: PostgresKpiApprovals::new(pool.clone()),
            kpi_targets: PostgresKpiTargets::new(pool.clone()),
            kpi_workspace: PostgresKpiWorkspace::new(pool.clone()),
            kpi_reviewers: PostgresKpiReviewers::new(pool.clone()),
            goal_cycles: PostgresGoalCycles::new(pool.clone()),
            goal_reports: PostgresGoalReports::new(pool.clone()),
            approvals: PostgresApprovals::new(pool.clone()),
            review_templates: PostgresReviewTemplates::new(pool.clone()),
            review_cycles: PostgresReviewCycles::new(pool.clone()),
            review_series: PostgresReviewPeriodSeries::new(pool.clone()),
            reviewer_setup: PostgresReviewReviewerSetup::new(pool.clone()),
            review_tasks: PostgresReviewTasks::new(pool.clone()),
            review_releases: PostgresReviewReleases::new(pool.clone()),
            sessions: SessionStore::new(pool),
            delivery: None,
        }
    }
    pub fn with_delivery(
        mut self,
        provider: crate::infrastructure::keycloak_admin::KeycloakAdmin,
        mail: crate::infrastructure::invitation_mail::SmtpInvitationMail,
    ) -> Self {
        self.delivery = Some(OnboardingDelivery { provider, mail });
        self
    }
}
