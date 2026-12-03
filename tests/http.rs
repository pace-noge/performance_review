use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use employee_performance::presentation::http::{api, openapi};
use serde_json::{Value, json};
use tower::ServiceExt;

#[tokio::test]
async fn health_route_matches_the_exported_contract() {
    let response = api()
        .oneshot(Request::get("/api/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap(),
        json!({"status": "ok"})
    );

    let contract = serde_json::to_value(openapi()).unwrap();
    let response = &contract["paths"]["/api/health"]["get"]["responses"]["200"];
    assert!(response["content"]["application/json"]["schema"].is_object());
}

#[test]
fn branch_contract_requires_code_and_country_and_allows_legacy_reads() {
    let contract = serde_json::to_value(openapi()).unwrap();
    let schemas = &contract["components"]["schemas"];
    let required = schemas["BranchInput"]["required"].as_array().unwrap();
    for field in ["name", "code", "country_code"] {
        assert!(required.contains(&json!(field)), "{field} must be required");
    }
    let legacy_required = schemas["BranchDto"]["required"].as_array().unwrap();
    for field in ["code", "country_code"] {
        assert!(
            !legacy_required.contains(&json!(field)),
            "{field} can be absent on legacy rows"
        );
        assert!(schemas["BranchDto"]["properties"][field].is_object());
    }
    let paths = &contract["paths"];
    assert!(paths["/api/companies/{company_id}/branches"]["post"]["responses"]["409"].is_object());
    assert!(
        paths["/api/companies/{company_id}/branches/{branch_id}"]["put"]["responses"]["409"]
            .is_object()
    );
}

#[test]
fn goal_creation_contract_distinguishes_created_from_pending_approval() {
    let contract = serde_json::to_value(openapi()).unwrap();
    let routes = &contract["paths"];
    let create = &routes["/api/companies/{company_id}/goals"]["post"];
    assert_eq!(create["operationId"], "create_goal");
    for status in ["201", "202"] {
        assert!(create["responses"][status]["content"]["application/json"]["schema"].is_object());
    }
    assert_eq!(
        routes["/api/companies/{company_id}/goals/creation-options"]["get"]["operationId"],
        "goal_creation_options"
    );
}

#[test]
fn kpi_contract_documents_decimal_targets_and_decision_errors() {
    let contract = serde_json::to_value(openapi()).unwrap();
    let schemas = &contract["components"]["schemas"];
    assert_eq!(
        schemas["KpiDraftDto"]["properties"]["default_target"]["type"],
        "string"
    );
    assert_eq!(
        schemas["KpiAssignmentDto"]["properties"]["target_override"]["type"],
        json!(["string", "null"])
    );
    let paths = &contract["paths"];
    let all_operation_ids: Vec<_> = paths
        .as_object()
        .unwrap()
        .values()
        .flat_map(|path| path.as_object().unwrap().values())
        .filter_map(|operation| operation["operationId"].as_str())
        .collect();
    for (path, methods) in paths.as_object().unwrap() {
        if path.contains("/kpis")
            || path.contains("/kpi-target-revisions")
            || path.ends_with("/my-kpis")
            || path.ends_with("/kpi-approval-inbox")
        {
            for operation in methods.as_object().unwrap().values() {
                let id = operation["operationId"].as_str().unwrap();
                assert_eq!(
                    all_operation_ids
                        .iter()
                        .filter(|&&other| other == id)
                        .count(),
                    1
                );
            }
        }
    }
    let approval = "/api/companies/{company_id}/kpis/{kpi_id}/branches/{branch_id}/approval";
    for status in ["403", "404", "409", "422"] {
        assert!(paths[approval]["post"]["responses"][status].is_object());
    }
    assert!(
        paths["/api/companies/{company_id}/kpi-target-revisions/{revision_id}"]["get"]["responses"]
            ["200"]
            .is_object()
    );
}

#[test]
fn kpi_check_in_contract_keeps_draft_compatibility_and_decimal_actuals() {
    let contract = serde_json::to_value(openapi()).unwrap();
    let schemas = &contract["components"]["schemas"];
    assert_eq!(
        schemas["KpiProgressModeDto"]["enum"],
        json!(["latest_value", "accumulate"])
    );
    assert!(
        !schemas["KpiDraftDto"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("progress_mode"))
    );
    assert_eq!(
        schemas["KpiCheckInInputDto"]["properties"]["actual"]["type"],
        "string"
    );
    let paths = &contract["paths"];
    let check_ins =
        &paths["/api/companies/{company_id}/kpis/{kpi_id}/employees/{employee_id}/check-ins"];
    assert_eq!(check_ins["get"]["operationId"], "get_kpi_check_in_history");
    assert_eq!(check_ins["post"]["operationId"], "record_kpi_check_in");
    assert!(check_ins["post"]["responses"]["422"].is_object());
}

#[test]
fn admin_legacy_migration_contract_exposes_import_and_scoring() {
    let contract = serde_json::to_value(openapi()).unwrap();
    let prefix = "/api/companies/{company_id}/goals/legacy-kpi-migration";
    for (suffix, method, id, success) in [
        ("/import", "post", "import_legacy_kpi_assignment", "200"),
        (
            "/{goal_id}/scoring",
            "put",
            "configure_imported_goal_scoring",
            "204",
        ),
    ] {
        let operation = &contract["paths"][format!("{prefix}{suffix}")][method];
        assert_eq!(operation["operationId"], id);
        for status in [success, "403", "404", "409", "422"] {
            assert!(operation["responses"][status].is_object(), "{id} {status}");
        }
    }
    let schemas = &contract["components"]["schemas"];
    assert_eq!(
        schemas["LegacyKpiScoringDto"]["properties"]["baseline"]["type"],
        "string"
    );
    assert_eq!(
        schemas["ImportedKpiDto"]["properties"]["target"]["type"],
        "string"
    );
}

#[test]
fn bulk_goal_assignment_contract_exposes_drafts_submission_and_outcomes() {
    let doc = serde_json::to_value(openapi()).unwrap();
    let base = "/api/companies/{company_id}/goals/assignments";
    for (suffix, method, code) in [
        ("", "post", "201"),
        ("", "get", "200"),
        ("/{batch_id}", "get", "200"),
        ("/{batch_id}", "put", "200"),
        ("/{batch_id}/submit", "post", "200"),
        ("/{batch_id}/outcomes", "get", "200"),
    ] {
        let operation = &doc["paths"][format!("{base}{suffix}")][method];
        assert!(
            operation["responses"][code].is_object(),
            "{method} {suffix}"
        );
    }
    let schemas = &doc["components"]["schemas"];
    assert_eq!(
        schemas["BulkRecipientDto"]["properties"]["target_override"]["type"],
        json!(["string", "null"])
    );
    assert_eq!(
        schemas["BulkDraftVersionDto"]["properties"]["revision"]["type"],
        "string"
    );
}

#[test]
fn bulk_goal_approval_contract_exposes_inbox_and_decisions() {
    let contract = serde_json::to_value(openapi()).unwrap();
    let prefix = "/api/companies/{company_id}/goals";
    for (suffix, method, operation_id) in [
        (
            "/assignment-approvals",
            "get",
            "list_bulk_goal_approval_inbox",
        ),
        (
            "/assignments/{batch_id}/branches/{branch_id}/decision",
            "post",
            "decide_bulk_goal_branch",
        ),
        (
            "/assignment-target-revisions/{revision_id}/decision",
            "post",
            "decide_bulk_goal_target",
        ),
        (
            "/assignments/{batch_id}/branches/{branch_id}/approval",
            "get",
            "get_bulk_goal_branch_approval",
        ),
    ] {
        let operation = &contract["paths"][format!("{prefix}{suffix}")][method];
        assert_eq!(operation["operationId"], operation_id);
        assert!(operation["responses"]["200"].is_object());
        assert!(operation["responses"]["403"].is_object());
    }
}

#[test]
fn bulk_goal_target_submission_contract_distinguishes_pending_and_applied() {
    let contract = serde_json::to_value(openapi()).unwrap();
    let path =
        "/api/companies/{company_id}/goals/assignments/{batch_id}/recipients/{employee_id}/target";
    let operation = &contract["paths"][path]["post"];
    assert_eq!(operation["operationId"], "propose_bulk_goal_target");
    for status in ["200", "202", "403", "404", "409", "422"] {
        assert!(operation["responses"][status].is_object());
    }
}
