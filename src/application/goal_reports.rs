use std::future::Future;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

use crate::domain::goals::{MeasureValue, Measurement};

use super::{access::CompanyContext, goals::GoalWriteError};

#[derive(Default)]
pub struct GoalReportFilter {
    pub cycle: Option<Uuid>,
    pub no_cycle: bool,
    pub goal_type: Option<String>,
    pub owner: Option<String>,
    pub category: Option<String>,
    pub branch: Option<String>,
    pub status: Option<String>,
    pub starts_from: Option<NaiveDate>,
    pub ends_through: Option<NaiveDate>,
    pub offset: u32,
}

pub struct GoalReportRow {
    pub id: Uuid,
    pub title: String,
    pub goal_type: String,
    pub owner: String,
    pub branch: Option<String>,
    pub cycle: Option<String>,
    pub category: Option<String>,
    pub subcategory: Option<String>,
    pub parent: Option<String>,
    pub starts_on: NaiveDate,
    pub ends_on: NaiveDate,
    pub progress: Option<Decimal>,
    pub expected: Option<Decimal>,
    pub lifecycle: String,
    pub health: Option<String>,
    pub health_source: Option<String>,
    pub check_in_at: Option<DateTime<Utc>>,
    pub outcome: Option<String>,
    pub check_in_note: Option<String>,
    pub closeout_note: Option<String>,
}

pub struct GoalReportResult {
    pub goal_id: Uuid,
    pub title: String,
    pub measurement: Option<Measurement>,
    pub actual: Option<MeasureValue>,
    pub progress: Option<Decimal>,
}

pub struct GoalReport {
    pub company: String,
    pub as_of: NaiveDate,
    pub generated_at: DateTime<Utc>,
    pub counts: Vec<(String, i64)>,
    pub total: i64,
    pub rows: Vec<GoalReportRow>,
    pub results: Vec<GoalReportResult>,
}

pub enum GoalReportOutput {
    Page,
    Export {
        include_results: bool,
        include_notes: bool,
    },
}

pub trait GoalReportReader {
    fn goal_report(
        &self,
        actor: &CompanyContext,
        filter: &GoalReportFilter,
        output: GoalReportOutput,
    ) -> impl Future<Output = Result<GoalReport, GoalWriteError>> + Send;
}

pub struct WorkbookExport {
    pub as_of: NaiveDate,
    pub content: Vec<u8>,
}

#[derive(Clone, Copy)]
pub struct WorkbookOptions {
    pub include_results: bool,
    pub include_notes: bool,
}

pub trait GoalWorkbookRenderer {
    fn render(
        &self,
        report: GoalReport,
        filter: GoalReportFilter,
        options: WorkbookOptions,
    ) -> impl Future<Output = Result<Vec<u8>, super::access::AccessError>> + Send;
}

pub async fn export_workbook(
    reader: &impl GoalReportReader,
    renderer: &impl GoalWorkbookRenderer,
    actor: &CompanyContext,
    filter: GoalReportFilter,
    options: WorkbookOptions,
) -> Result<WorkbookExport, GoalWriteError> {
    let report = reader
        .goal_report(
            actor,
            &filter,
            GoalReportOutput::Export {
                include_results: options.include_results,
                include_notes: options.include_notes,
            },
        )
        .await?;
    let as_of = report.as_of;
    let content = renderer
        .render(report, filter, options)
        .await
        .map_err(GoalWriteError::Storage)?;
    Ok(WorkbookExport { as_of, content })
}
