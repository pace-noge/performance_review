use super::goals::GoalCategory;
use super::{access::CompanyContext, company_data::CompanyDataError as Error};
use std::future::Future;
use uuid::Uuid;

pub struct Profile {
    pub display_name: String,
    pub legal_name: String,
    pub code: String,
    pub time_zone: String,
}
pub enum Selector {
    GoalOwner,
    Manager,
    Employee(Uuid),
    Job(Uuid),
    Position(Uuid),
}
pub struct Stage {
    pub all_required: bool,
    pub selectors: Vec<Selector>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Workflow {
    #[default]
    KpiCreation,
    KpiTargetChange,
    GoalCreation,
    GoalEdit,
    GoalProgress,
}
impl Workflow {
    pub const fn key(self) -> &'static str {
        match self {
            Self::KpiCreation => "kpi_creation",
            Self::KpiTargetChange => "kpi_target_change",
            Self::GoalCreation => "goal_creation",
            Self::GoalEdit => "goal_edit",
            Self::GoalProgress => "goal_progress",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [
            Self::KpiCreation,
            Self::KpiTargetChange,
            Self::GoalCreation,
            Self::GoalEdit,
            Self::GoalProgress,
        ]
        .into_iter()
        .find(|workflow| workflow.key() == key)
    }
}
pub struct Policy {
    pub parallel: bool,
    pub workflow: Workflow,
    pub branch_id: Option<Uuid>,
    pub enabled: bool,
    pub stages: Vec<Stage>,
}
#[derive(Default)]
pub struct ProgressDateSettings {
    pub individual: bool,
    pub team: bool,
    pub organization: bool,
    pub company: bool,
}

pub struct Settings {
    pub goal_categories: Vec<GoalCategory>,
    pub progress_dates: ProgressDateSettings,
    pub profile: Profile,
    pub policies: Vec<Policy>,
    pub employees: Vec<(Uuid, String)>,
}
type Result<T> = std::result::Result<T, Error>;

pub trait SettingsReader {
    fn settings(&self, actor: &CompanyContext) -> impl Future<Output = Result<Settings>> + Send;
}

pub trait SettingsWriter {
    fn update_progress_dates(
        &self,
        company: Uuid,
        settings: ProgressDateSettings,
    ) -> impl Future<Output = Result<()>> + Send;

    fn add_goal_category(
        &self,
        company: Uuid,
        parent: Option<Uuid>,
        name: String,
    ) -> impl Future<Output = Result<Uuid>> + Send;

    fn update_profile(
        &self,
        company: Uuid,
        profile: Profile,
    ) -> impl Future<Output = Result<()>> + Send;
    fn set_policy(
        &self,
        company: Uuid,
        workflow: Workflow,
        branch: Option<Uuid>,
        enabled: Option<bool>,
        stages: Vec<Stage>,
        parallel: Option<bool>,
    ) -> impl Future<Output = Result<()>> + Send;
}
pub async fn settings(repo: &impl SettingsReader, actor: &CompanyContext) -> Result<Settings> {
    if !actor.policy.can_manage_any_branch() {
        return Err(Error::Forbidden);
    }
    repo.settings(actor).await
}
pub async fn update_profile(
    repo: &impl SettingsWriter,
    actor: &CompanyContext,
    mut profile: Profile,
) -> Result<()> {
    if !actor.policy.can_manage_company() {
        return Err(Error::Forbidden);
    }
    for field in [
        &mut profile.display_name,
        &mut profile.legal_name,
        &mut profile.code,
        &mut profile.time_zone,
    ] {
        *field = field.trim().to_owned();
        if field.is_empty() || field.chars().count() > 120 {
            return Err(Error::Invalid);
        }
    }
    repo.update_profile(actor.company_id, profile).await
}
pub async fn set_policy(
    repo: &impl SettingsWriter,
    actor: &CompanyContext,
    branch: Option<Uuid>,
    enabled: Option<bool>,
    stages: Vec<Stage>,
) -> Result<()> {
    set_workflow_policy(repo, actor, Workflow::KpiCreation, branch, enabled, stages).await
}
pub async fn set_workflow_policy(
    repo: &impl SettingsWriter,
    actor: &CompanyContext,
    workflow: Workflow,
    branch: Option<Uuid>,
    enabled: Option<bool>,
    stages: Vec<Stage>,
) -> Result<()> {
    set_ordered_policy(repo, actor, workflow, branch, enabled, stages, None).await
}

pub async fn set_ordered_policy(
    repo: &impl SettingsWriter,
    actor: &CompanyContext,
    workflow: Workflow,
    branch: Option<Uuid>,
    enabled: Option<bool>,
    stages: Vec<Stage>,
    parallel: Option<bool>,
) -> Result<()> {
    if !branch.map_or_else(
        || actor.policy.can_manage_company(),
        |id| actor.policy.can_manage_branch(id),
    ) {
        return Err(Error::Forbidden);
    }
    if branch.is_none() && enabled.is_none() {
        return Err(Error::Invalid);
    }
    if enabled == Some(true) {
        if stages.is_empty()
            || stages.len() > 20
            || stages.iter().any(|stage| {
                stage.selectors.is_empty()
                    || stage.selectors.len() > 50
                    || (matches!(workflow, Workflow::KpiCreation | Workflow::KpiTargetChange)
                        && stage
                            .selectors
                            .iter()
                            .any(|s| matches!(s, Selector::GoalOwner)))
            })
        {
            return Err(Error::Invalid);
        }
    } else if !stages.is_empty() {
        return Err(Error::Invalid);
    }
    repo.set_policy(
        actor.company_id,
        workflow,
        branch,
        enabled,
        stages,
        parallel,
    )
    .await
}

pub async fn update_progress_dates(
    repo: &impl SettingsWriter,
    actor: &CompanyContext,
    settings: ProgressDateSettings,
) -> Result<()> {
    if !actor.policy.can_manage_company() {
        return Err(Error::Forbidden);
    }
    repo.update_progress_dates(actor.company_id, settings).await
}

pub async fn add_goal_category(
    repo: &impl SettingsWriter,
    actor: &CompanyContext,
    parent: Option<Uuid>,
    name: String,
) -> Result<Uuid> {
    if !actor.policy.can_manage_company() {
        return Err(Error::Forbidden);
    }
    let name = name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(Error::Invalid);
    }
    repo.add_goal_category(actor.company_id, parent, name).await
}
