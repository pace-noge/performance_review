use chrono::NaiveDate;
use rust_decimal::{Decimal, prelude::ToPrimitive};
use rust_xlsxwriter::{Format, Workbook, Worksheet, XlsxError};

use crate::{
    application::{
        access::AccessError,
        goal_reports::{GoalReport, GoalReportFilter, GoalWorkbookRenderer, WorkbookOptions},
    },
    domain::goals::{MeasureValue, Measurement, NumericKind},
};

pub(crate) struct XlsxGoalWorkbook;

impl GoalWorkbookRenderer for XlsxGoalWorkbook {
    async fn render(
        &self,
        report: GoalReport,
        filter: GoalReportFilter,
        options: WorkbookOptions,
    ) -> Result<Vec<u8>, AccessError> {
        let content = tokio::task::spawn_blocking(move || {
            workbook(
                report,
                filter,
                options.include_results,
                options.include_notes,
            )
        })
        .await??;
        Ok(content)
    }
}

fn workbook(
    report: GoalReport,
    filter: GoalReportFilter,
    include_results: bool,
    include_notes: bool,
) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let date = Format::new().set_num_format("yyyy-mm-dd");
    let percent = Format::new().set_num_format("0.0%");
    let heading = Format::new().set_bold();
    let summary = book.add_worksheet().set_name("Summary")?;
    headers(summary, &["Field", "Value"], &heading)?;
    summary.set_column_width(0, 28)?.set_column_width(1, 40)?;
    let filters = [
        ("Company", report.company),
        ("Generated at (UTC)", report.generated_at.to_rfc3339()),
        (
            "Cycle",
            if filter.no_cycle {
                "No cycle".into()
            } else {
                filter.cycle.map_or_else(
                    || "All cycles".into(),
                    |id| {
                        report
                            .rows
                            .first()
                            .and_then(|row| row.cycle.clone())
                            .unwrap_or_else(|| id.to_string())
                    },
                )
            },
        ),
        ("Goal type", filter.goal_type.unwrap_or_default()),
        ("Owner", filter.owner.unwrap_or_default()),
        ("Category", filter.category.unwrap_or_default()),
        ("Owner’s branch", filter.branch.unwrap_or_default()),
        ("Status", filter.status.unwrap_or_default()),
    ];
    for (index, (key, value)) in filters.into_iter().enumerate() {
        summary
            .write_string(index as u32 + 1, 0, key)?
            .write_string(index as u32 + 1, 1, value)?;
    }
    for (row, label, value) in [
        (9, "Starts on or after", filter.starts_from),
        (10, "Ends on or before", filter.ends_through),
        (11, "As of", Some(report.as_of)),
    ] {
        summary.write_string(row, 0, label)?;
        if let Some(value) = value {
            write_date(summary, row, 1, value, &date)?;
        }
    }
    summary
        .write_string(12, 0, "Matching goals")?
        .write_number(12, 1, report.total as f64)?;
    for (index, (key, value)) in report.counts.into_iter().enumerate() {
        let row = index as u32 + 13;
        summary
            .write_string(row, 0, label(&key))?
            .write_number(row, 1, value as f64)?;
    }
    let goals = book.add_worksheet().set_name("Goals")?;
    let mut columns = vec![
        "Goal ID",
        "Goal",
        "Type",
        "Owner",
        "Owner’s branch",
        "Cycle",
        "Category",
        "Subcategory",
        "Aligned goal",
        "Start",
        "End",
        "Approved progress",
        "Expected progress",
        "Lifecycle",
        "Health",
        "Health source",
        "Last check-in (UTC)",
        "Outcome",
    ];
    if include_notes {
        columns.extend(["Check-in note", "Closeout note"]);
    }
    headers(goals, &columns, &heading)?;
    goals
        .set_column_width(0, 38)?
        .set_column_width(1, 40)?
        .set_column_width(3, 24)?;
    for (index, entry) in report.rows.into_iter().enumerate() {
        let row = index as u32 + 1;
        for (col, value) in [
            entry.id.to_string(),
            entry.title,
            label(&entry.goal_type),
            entry.owner,
            entry.branch.unwrap_or_default(),
            entry.cycle.unwrap_or_default(),
            entry.category.unwrap_or_default(),
            entry.subcategory.unwrap_or_default(),
            entry.parent.unwrap_or_default(),
        ]
        .into_iter()
        .enumerate()
        {
            goals.write_string(row, col as u16, value)?;
        }
        write_date(goals, row, 9, entry.starts_on, &date)?;
        write_date(goals, row, 10, entry.ends_on, &date)?;
        write_percent(goals, row, 11, entry.progress, &percent)?;
        write_percent(goals, row, 12, entry.expected, &percent)?;
        goals
            .write_string(row, 13, label(&entry.lifecycle))?
            .write_string(
                row,
                14,
                entry.health.as_deref().map(label).unwrap_or_default(),
            )?
            .write_string(
                row,
                15,
                entry
                    .health_source
                    .as_deref()
                    .map(label)
                    .unwrap_or_default(),
            )?
            .write_string(
                row,
                16,
                entry
                    .check_in_at
                    .map(|value| value.to_rfc3339())
                    .unwrap_or_default(),
            )?
            .write_string(
                row,
                17,
                entry.outcome.as_deref().map(label).unwrap_or_default(),
            )?;
        if include_notes {
            goals
                .write_string(row, 18, entry.check_in_note.unwrap_or_default())?
                .write_string(row, 19, entry.closeout_note.unwrap_or_default())?;
        }
    }
    goals.autofilter(0, 0, report.total as u32, columns.len() as u16 - 1)?;
    if include_results {
        let results = book.add_worksheet().set_name("Key Results")?;
        headers(
            results,
            &[
                "Goal ID",
                "Result",
                "Measurement",
                "Target",
                "Approved value",
                "Currency",
                "Progress",
            ],
            &heading,
        )?;
        results
            .set_column_width(0, 38)?
            .set_column_width(1, 40)?
            .set_column_width(2, 20)?;
        let count = report.results.len();
        for (index, entry) in report.results.into_iter().enumerate() {
            let row = index as u32 + 1;
            results
                .write_string(row, 0, entry.goal_id.to_string())?
                .write_string(row, 1, entry.title)?;
            let kind = match entry.measurement {
                Some(Measurement::Numeric { kind, target, .. }) => {
                    write_number(results, row, 3, target)?;
                    match kind {
                        NumericKind::Currency { code } => {
                            results.write_string(row, 5, code)?;
                            "Currency"
                        }
                        NumericKind::Percentage => "Percentage",
                        NumericKind::Rating { .. } => "Rating",
                        NumericKind::Number => "Number",
                    }
                }
                Some(Measurement::Boolean { target }) => {
                    results.write_boolean(row, 3, target)?;
                    "Yes/No"
                }
                Some(Measurement::Date { target, .. }) => {
                    write_date(results, row, 3, target, &date)?;
                    "Date"
                }
                None => "Rollup",
            };
            results.write_string(row, 2, kind)?;
            match entry.actual {
                Some(MeasureValue::Decimal(value) | MeasureValue::Money { value, .. }) => {
                    write_number(results, row, 4, value)?
                }
                Some(MeasureValue::Boolean(value)) => {
                    results.write_boolean(row, 4, value)?;
                }
                Some(MeasureValue::Date(value)) => write_date(results, row, 4, value, &date)?,
                None => {}
            }
            write_percent(results, row, 6, entry.progress, &percent)?;
        }
        results.autofilter(0, 0, count as u32, 6)?;
    }
    book.save_to_buffer()
}

fn label(key: &str) -> String {
    let text = key.replace('_', " ");
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn headers(sheet: &mut Worksheet, labels: &[&str], format: &Format) -> Result<(), XlsxError> {
    for (index, label) in labels.iter().enumerate() {
        sheet.write_string_with_format(0, index as u16, *label, format)?;
    }
    sheet.set_freeze_panes(1, 0)?;
    Ok(())
}

fn write_date(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    value: NaiveDate,
    format: &Format,
) -> Result<(), XlsxError> {
    if value < NaiveDate::from_ymd_opt(1900, 1, 1).unwrap()
        || value > NaiveDate::from_ymd_opt(9999, 12, 31).unwrap()
    {
        sheet.write_string(row, col, value.to_string())?;
    } else {
        sheet.write_date_with_format(row, col, value, format)?;
    }
    Ok(())
}

fn write_number(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    value: Decimal,
) -> Result<(), XlsxError> {
    if let Some(value) = value.to_f64() {
        sheet.write_number(row, col, value)?;
    }
    Ok(())
}

fn write_percent(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    value: Option<Decimal>,
    format: &Format,
) -> Result<(), XlsxError> {
    if let Some(value) = value.and_then(|value| value.to_f64()) {
        sheet.write_number_with_format(row, col, value / 100.0, format)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::goal_reports::{GoalReportResult, GoalReportRow};
    use uuid::Uuid;

    #[test]
    fn writes_filtered_and_empty_workbooks() {
        let day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let id = Uuid::new_v4();
        let report = GoalReport {
            company: "Example".into(),
            as_of: day,
            generated_at: chrono::Utc::now(),
            counts: vec![("active".into(), 1)],
            total: 1,
            rows: vec![GoalReportRow {
                id,
                title: "=example".into(),
                goal_type: "team".into(),
                owner: "Alex".into(),
                branch: None,
                cycle: None,
                category: None,
                subcategory: None,
                parent: None,
                starts_on: day,
                ends_on: day,
                progress: Some(Decimal::from(50)),
                expected: Some(Decimal::from(100)),
                lifecycle: "active".into(),
                health: Some("off_track".into()),
                health_source: Some("automatic".into()),
                check_in_at: None,
                outcome: None,
                check_in_note: None,
                closeout_note: None,
            }],
            results: vec![
                GoalReportResult {
                    goal_id: id,
                    title: "Approval".into(),
                    measurement: Some(Measurement::Boolean { target: false }),
                    actual: Some(MeasureValue::Boolean(false)),
                    progress: Some(Decimal::from(100)),
                },
                GoalReportResult {
                    goal_id: id,
                    title: "Due".into(),
                    measurement: Some(Measurement::Date {
                        target: day,
                        direction: crate::domain::goals::DateDirection::OnOrBefore,
                    }),
                    actual: Some(MeasureValue::Date(day)),
                    progress: None,
                },
            ],
        };
        let bytes = workbook(report, GoalReportFilter::default(), true, true).unwrap();
        assert!(bytes.starts_with(b"PK"));
        assert!(
            bytes
                .windows(b"xl/worksheets/sheet3.xml".len())
                .any(|part| part == b"xl/worksheets/sheet3.xml")
        );
        let empty = GoalReport {
            company: "Example".into(),
            as_of: day,
            generated_at: chrono::Utc::now(),
            counts: vec![],
            total: 0,
            rows: vec![],
            results: vec![],
        };
        assert!(
            workbook(empty, GoalReportFilter::default(), true, false)
                .unwrap()
                .starts_with(b"PK")
        );
    }
}
