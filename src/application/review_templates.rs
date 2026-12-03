use std::future::Future;
use uuid::Uuid;

use super::{access::CompanyContext, reviews::ReviewError};

pub use super::reviews::{ReviewError as TemplateError, authorize};
use crate::domain::review_templates::{RatingLevel, Template};

pub struct TemplateRecord {
    pub id: Uuid,
    pub revision: i64,
    pub archived: bool,
    pub version: i32,
    pub draft: bool,
    pub definition: Template,
}

pub struct RatingScale {
    pub id: Uuid,
    pub name: String,
    pub levels: Vec<RatingLevel>,
    pub revision: i64,
}

pub enum Change {
    Save(Template),
    Publish,
    NewDraft,
    Archive,
}

pub trait ReviewTemplatesRepository {
    fn templates(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> impl Future<Output = Result<Vec<TemplateRecord>, ReviewError>> + Send;
    fn template(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        version: Option<i32>,
    ) -> impl Future<Output = Result<TemplateRecord, ReviewError>> + Send;
    fn create_template(
        &self,
        actor: &CompanyContext,
        definition: Template,
    ) -> impl Future<Output = Result<Uuid, ReviewError>> + Send;
    fn change_template(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        revision: i64,
        change: Change,
    ) -> impl Future<Output = Result<(), ReviewError>> + Send;
    fn rating_scales(
        &self,
        actor: &CompanyContext,
    ) -> impl Future<Output = Result<Vec<RatingScale>, ReviewError>> + Send;
    fn save_rating_scale(
        &self,
        actor: &CompanyContext,
        existing: Option<(Uuid, i64)>,
        name: String,
        levels: Vec<RatingLevel>,
    ) -> impl Future<Output = Result<Uuid, ReviewError>> + Send;
}
