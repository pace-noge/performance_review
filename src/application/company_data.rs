use super::access::AccessError;

#[derive(Debug)]
pub enum CompanyDataError {
    Forbidden,
    Invalid,
    NotFound,
    Storage(AccessError),
}
