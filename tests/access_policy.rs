use employee_performance::domain::access::{AccessGrant, AccessPolicy};

#[test]
fn company_admin_can_manage_company_and_all_branches() {
    let context = AccessPolicy::new(vec![AccessGrant::CompanyAdmin]);
    assert!(context.can_manage_company());
    assert!(context.can_manage_branch(1));
    assert!(context.can_manage_branch(2));
}

#[test]
fn branch_admin_can_manage_only_granted_branches() {
    let context = AccessPolicy::new(vec![AccessGrant::BranchAdmin(1)]);
    assert!(!context.can_manage_company());
    assert!(context.can_manage_branch(1));
    assert!(!context.can_manage_branch(2));
}

#[test]
fn employee_has_no_administrative_permissions() {
    let context = AccessPolicy::new(vec![AccessGrant::<u128>::Employee]);
    assert!(!context.can_manage_company());
    assert!(!context.can_manage_branch(1));
}

#[test]
fn navigation_access_combines_employee_and_branch_roles() {
    let policy = AccessPolicy::new(vec![AccessGrant::Employee, AccessGrant::BranchAdmin(1)]);
    assert!(policy.has_employee_access());
    assert!(policy.can_manage_any_branch());
    assert!(!policy.can_manage_company());

    let admin = AccessPolicy::<u128>::new(vec![AccessGrant::CompanyAdmin]);
    assert!(admin.can_manage_any_branch());
    assert!(!admin.has_employee_access());

    let employee = AccessPolicy::<u128>::new(vec![AccessGrant::Employee]);
    assert!(employee.has_employee_access());
    assert!(!employee.can_manage_any_branch());
}
