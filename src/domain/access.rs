/// A role grant already scoped to the active company membership.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessGrant<BranchId> {
    CompanyAdmin,
    BranchAdmin(BranchId),
    Employee,
}

/// Evaluates administrative permissions for an active membership.
pub struct AccessPolicy<BranchId> {
    grants: Vec<AccessGrant<BranchId>>,
}

impl<BranchId: PartialEq> AccessPolicy<BranchId> {
    pub fn new(grants: Vec<AccessGrant<BranchId>>) -> Self {
        Self { grants }
    }

    pub fn can_manage_company(&self) -> bool {
        self.grants.contains(&AccessGrant::CompanyAdmin)
    }

    pub fn can_manage_any_branch(&self) -> bool {
        self.can_manage_company()
            || self
                .grants
                .iter()
                .any(|grant| matches!(grant, AccessGrant::BranchAdmin(_)))
    }

    pub fn has_employee_access(&self) -> bool {
        self.grants.contains(&AccessGrant::Employee)
    }

    pub fn can_manage_branch(&self, branch_id: BranchId) -> bool {
        self.can_manage_company() || self.grants.contains(&AccessGrant::BranchAdmin(branch_id))
    }
}
