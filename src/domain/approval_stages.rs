//! Stage selection and outcomes for ordered and parallel approvals.

#[derive(Debug, PartialEq, Eq)]
pub enum StageSelectionError {
    Required,
    NotCurrent,
}

pub fn select_stage(
    parallel: bool,
    current: i32,
    requested: Option<i32>,
) -> Result<i32, StageSelectionError> {
    if parallel {
        requested.ok_or(StageSelectionError::Required)
    } else if requested.is_some_and(|stage| stage != current) {
        Err(StageSelectionError::NotCurrent)
    } else {
        Ok(current)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum StageOutcome {
    Waiting,
    Passed,
    Failed,
}

pub fn evaluate_votes(
    all_required: bool,
    approved: bool,
    rejected: bool,
    waiting: bool,
) -> StageOutcome {
    use StageOutcome::{Failed, Passed, Waiting};

    if all_required {
        if rejected {
            Failed
        } else if waiting {
            Waiting
        } else {
            Passed
        }
    } else if approved {
        Passed
    } else if waiting {
        Waiting
    } else {
        Failed
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PassedStage {
    AdvanceTo(i32),
    WaitForParallelStages,
    Finalize,
}

pub fn after_pass(parallel: bool, next_unpassed: Option<i32>) -> PassedStage {
    match next_unpassed {
        None => PassedStage::Finalize,
        Some(_) if parallel => PassedStage::WaitForParallelStages,
        Some(stage) => PassedStage::AdvanceTo(stage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_stages_default_to_current_and_parallel_stages_require_a_selection() {
        assert_eq!(select_stage(false, 2, None), Ok(2));
        assert_eq!(select_stage(false, 2, Some(2)), Ok(2));
        assert_eq!(
            select_stage(false, 2, Some(3)),
            Err(StageSelectionError::NotCurrent)
        );
        assert_eq!(
            select_stage(true, 2, None),
            Err(StageSelectionError::Required)
        );
        assert_eq!(select_stage(true, 2, Some(3)), Ok(3));
    }

    #[test]
    fn a_pass_advances_only_ordered_workflows_and_finalizes_only_after_all_stages() {
        assert_eq!(after_pass(false, Some(3)), PassedStage::AdvanceTo(3));
        assert_eq!(
            after_pass(true, Some(3)),
            PassedStage::WaitForParallelStages
        );
        assert_eq!(after_pass(false, None), PassedStage::Finalize);
        assert_eq!(after_pass(true, None), PassedStage::Finalize);
    }

    #[test]
    fn all_required_fails_on_rejection_and_any_required_passes_on_approval() {
        use StageOutcome::{Failed, Passed, Waiting};
        assert_eq!(evaluate_votes(true, true, true, true), Failed);
        assert_eq!(evaluate_votes(true, true, false, true), Waiting);
        assert_eq!(evaluate_votes(true, true, false, false), Passed);
        assert_eq!(evaluate_votes(false, true, true, true), Passed);
        assert_eq!(evaluate_votes(false, false, true, true), Waiting);
        assert_eq!(evaluate_votes(false, false, true, false), Failed);
    }
}
