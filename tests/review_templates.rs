use employee_performance::{
    application::{
        access::{CompanyContext, require_company},
        review_templates::{Change, ReviewTemplatesRepository, TemplateError},
    },
    domain::{
        review_scoring::{Answer, Response, Score, score},
        review_templates::{
            Category, Indicator, LegendColor, Question, RatingLevel, ReviewPurpose, ReviewerRole,
            ScoreBand, Template, validate,
        },
    },
    infrastructure::{PostgresReviewTemplates, access::PostgresAccess},
};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

fn item(question: Question) -> Indicator {
    Indicator {
        id: Uuid::new_v4(),
        name: "Indicator".into(),
        prompt: "What did you observe?".into(),
        guidance: String::new(),
        question,
        roles: vec![ReviewerRole::Manager],
        required: true,
        allow_not_observed: true,
        require_comment: false,
        evidence_link: Default::default(),
        scored: true,
        weight: None,
    }
}

fn category(name: &str, weight: i64, indicators: Vec<Indicator>) -> Category {
    Category {
        id: Uuid::new_v4(),
        name: name.into(),
        weight: Some(Decimal::from(weight)),
        indicators,
    }
}

fn definition() -> Template {
    Template {
        name: "Review".into(),
        instructions: String::new(),
        purpose: ReviewPurpose::Evaluation,
        scored_roles: vec![ReviewerRole::Manager],
        scoring_enabled: None,
        show_numeric_score: true,
        categories: vec![
            category(
                "Delivery",
                60,
                vec![
                    item(Question::Points {
                        maximum: Decimal::from(20),
                        increment: Decimal::ONE,
                    }),
                    item(Question::Percentage {
                        increment: Decimal::ONE,
                    }),
                ],
            ),
            category(
                "Competency",
                30,
                vec![item(Question::Rating {
                    levels: (1..=5)
                        .map(|level| RatingLevel {
                            level,
                            label: level.to_string(),
                            description: String::new(),
                            color: LegendColor::try_from("#2563EB".to_owned()).unwrap(),
                            score: Some(Decimal::from((level - 1) * 25)),
                        })
                        .collect(),
                })],
            ),
            category(
                "Compliance",
                10,
                vec![item(Question::YesNo {
                    expected: Some(false),
                })],
            ),
        ],
        legend: [0, 60, 75, 85, 95]
            .into_iter()
            .enumerate()
            .map(|(i, minimum)| ScoreBand {
                minimum: Decimal::from(minimum),
                label: (i + 1).to_string(),
                description: String::new(),
                color: LegendColor::try_from("#2563EB".to_owned()).unwrap(),
            })
            .collect(),
    }
}

#[test]
fn mixed_answer_score_and_legend_respect_weights_and_missing_evidence() {
    let mut definition = definition();
    assert!(validate(&definition).is_empty());
    let mut responses: Vec<_> = definition
        .categories
        .iter()
        .flat_map(|category| &category.indicators)
        .zip([
            Answer::Points(Decimal::from(16)),
            Answer::Percentage(Decimal::from(90)),
            Answer::Rating(4),
            Answer::YesNo(false),
        ])
        .map(|(item, answer)| Response {
            indicator_id: item.id,
            answer,
            comment: String::new(),
            evidence_link: None,
        })
        .collect();
    let result = score(&definition, ReviewerRole::Manager, &responses).unwrap();
    let Score::Complete { total, band, .. } = result else {
        panic!("expected complete score");
    };
    assert_eq!(total, Decimal::new(8350, 2));
    assert_eq!(band.label, "3");

    responses[0].answer = Answer::NotObserved;
    let Score::Complete { total, .. } =
        score(&definition, ReviewerRole::Manager, &responses).unwrap()
    else {
        panic!("expected complete score");
    };
    assert_eq!(total, Decimal::new(8650, 2));
    responses[1].answer = Answer::NotObserved;
    assert!(matches!(
        score(&definition, ReviewerRole::Manager, &responses),
        Ok(Score::Incomplete { .. })
    ));
    responses.pop();
    assert!(score(&definition, ReviewerRole::Manager, &responses).is_err());
    definition.categories[0].weight = Some(Decimal::ONE);
    assert!(!validate(&definition).is_empty());
}

async fn actor(repo: &PostgresAccess, pool: &PgPool, company: Uuid, role: &str) -> CompanyContext {
    let user = Uuid::new_v4();
    let member = Uuid::new_v4();
    sqlx::query("INSERT INTO users(id,issuer,subject) VALUES($1,'review-test',$2)")
        .bind(user)
        .bind(user.to_string())
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO company_memberships(id,company_id,user_id) VALUES($1,$2,$3)")
        .bind(member)
        .bind(company)
        .bind(user)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO access_grants(id,company_id,membership_id,role) VALUES($1,$2,$3,$4)")
        .bind(Uuid::new_v4())
        .bind(company)
        .bind(member)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    require_company(repo, user, company).await.unwrap().unwrap()
}

#[sqlx::test(migrations = "./migrations")]
async fn company_template_versions_survive_concurrent_publish_edit_and_archive(pool: PgPool) {
    let company = Uuid::new_v4();
    let foreign = Uuid::new_v4();
    sqlx::query("INSERT INTO companies(id,display_name,legal_name,code) VALUES($1,'First','First','first'),($2,'Other','Other','other')")
        .bind(company).bind(foreign).execute(&pool).await.unwrap();
    let access = PostgresAccess::new(pool.clone());
    let repo = PostgresReviewTemplates::new(pool.clone());
    let admin = actor(&access, &pool, company, "company_admin").await;
    let outsider = actor(&access, &pool, foreign, "company_admin").await;
    let employee = actor(&access, &pool, company, "employee").await;
    let id = repo
        .create_template(&admin, definition())
        .await
        .unwrap_or_else(|_| panic!("create template"));
    assert!(matches!(
        repo.template(&outsider, id, None).await,
        Err(TemplateError::NotFound)
    ));
    assert!(matches!(
        repo.templates(&employee, 0).await,
        Err(TemplateError::Forbidden)
    ));
    let (first, second) = tokio::join!(
        repo.change_template(&admin, id, 1, Change::Publish),
        repo.change_template(&admin, id, 1, Change::Publish),
    );
    assert_ne!(first.is_ok(), second.is_ok());
    repo.change_template(&admin, id, 2, Change::NewDraft)
        .await
        .unwrap_or_else(|_| panic!("new draft"));
    let mut edited = definition();
    edited.name = "Updated".into();
    repo.change_template(&admin, id, 3, Change::Save(edited))
        .await
        .unwrap_or_else(|_| panic!("save draft"));
    repo.change_template(&admin, id, 4, Change::Archive)
        .await
        .unwrap_or_else(|_| panic!("archive"));
    let archived = repo
        .template(&admin, id, None)
        .await
        .unwrap_or_else(|_| panic!("find archived draft"));
    assert_eq!(archived.definition.name, "Updated");
    assert!(archived.archived && archived.draft);
    let published = repo
        .template(&admin, id, Some(1))
        .await
        .unwrap_or_else(|_| panic!("find published version"));
    assert_eq!(published.definition.name, "Review");
    assert!(!published.draft);
}

#[test]
fn legend_colors_accept_hex_and_preserve_legacy_values() {
    for color in ["#2563EB", "#ffffff", "blue", "gray"] {
        let json = serde_json::to_string(color).unwrap();
        let parsed = serde_json::from_str::<LegendColor>(&json).unwrap();
        assert_eq!(serde_json::to_string(&parsed).unwrap(), json);
    }
    for color in ["#fff", "#00000080", "url(example)", "#XYZ000"] {
        assert!(LegendColor::try_from(color.to_owned()).is_err());
    }
}

#[test]
fn new_templates_score_the_same_questions_for_any_review_role() {
    let mut definition = definition();
    definition.scoring_enabled = Some(true);
    definition.scored_roles.clear();
    for indicator in definition
        .categories
        .iter_mut()
        .flat_map(|category| &mut category.indicators)
    {
        indicator.roles.clear();
    }
    let responses: Vec<_> = definition
        .categories
        .iter()
        .flat_map(|category| &category.indicators)
        .zip([
            Answer::Points(Decimal::from(16)),
            Answer::Percentage(Decimal::from(90)),
            Answer::Rating(4),
            Answer::YesNo(false),
        ])
        .map(|(item, answer)| Response {
            indicator_id: item.id,
            answer,
            comment: String::new(),
            evidence_link: None,
        })
        .collect();
    for role in [
        ReviewerRole::SelfReview,
        ReviewerRole::Peer,
        ReviewerRole::Manager,
        ReviewerRole::Evaluator,
    ] {
        let Score::Complete { total, .. } = score(&definition, role, &responses).unwrap() else {
            panic!("expected score")
        };
        assert_eq!(total, Decimal::new(8350, 2));
    }
    let stored = serde_json::to_value(&definition).unwrap();
    assert_eq!(stored["scoring_enabled"], true);
    assert!(
        !stored["categories"][0]["indicators"][0]
            .as_object()
            .unwrap()
            .contains_key("roles")
    );
}

#[test]
fn scored_choice_questions_distinguish_credit_from_missing_answers() {
    let mut template = definition();
    template.scoring_enabled = Some(true);
    template.scored_roles.clear();
    let single = item(Question::SingleSelect {
        options: vec!["Met".into(), "Partially met".into(), "Missed".into()],
        scores: vec![
            Some(Decimal::ONE_HUNDRED),
            Some(Decimal::from(50)),
            Some(Decimal::ZERO),
        ],
    });
    let checklist = item(Question::MultiSelect {
        options: vec!["A".into(), "B".into(), "C".into(), "Other".into()],
        credited_options: vec![0, 1, 2],
    });
    let mut responses = [
        Response {
            indicator_id: single.id,
            answer: Answer::SingleSelect(1),
            comment: String::new(),
            evidence_link: None,
        },
        Response {
            indicator_id: checklist.id,
            answer: Answer::MultiSelect(vec![0, 2, 3]),
            comment: String::new(),
            evidence_link: None,
        },
    ];
    template.categories = vec![category("Delivery", 100, vec![single, checklist])];
    let calculate = |responses: &[Response]| {
        let Score::Complete { total, .. } =
            score(&template, ReviewerRole::Manager, responses).unwrap()
        else {
            panic!("expected a complete score");
        };
        total
    };
    assert_eq!(calculate(&responses), Decimal::new(5833, 2));
    responses[1].answer = Answer::MultiSelect(vec![]);
    assert_eq!(calculate(&responses), Decimal::from(25));
    responses[1].answer = Answer::NotObserved;
    assert_eq!(calculate(&responses), Decimal::from(50));
    assert!(score(&template, ReviewerRole::Manager, &responses[..1]).is_err());
    responses[1].answer = Answer::MultiSelect(vec![1, 1]);
    assert!(score(&template, ReviewerRole::Manager, &responses).is_err());
    let mut invalid = template.clone();
    if let Question::SingleSelect { scores, .. } = &mut invalid.categories[0].indicators[0].question
    {
        scores[0] = None;
    }
    assert!(!validate(&invalid).is_empty());
    if let Question::MultiSelect {
        credited_options, ..
    } = &mut template.categories[0].indicators[1].question
    {
        credited_options.clear();
    }
    assert!(!validate(&template).is_empty());
}

#[test]
fn existing_unscored_choice_questions_load_without_scoring_fields() {
    let question: Question =
        serde_json::from_str(r#"{"type":"multi_select","options":["One","Two"]}"#).unwrap();
    assert!(
        matches!(question, Question::MultiSelect { credited_options, .. } if credited_options.is_empty())
    );
    let question: Question =
        serde_json::from_str(r#"{"type":"single_select","options":["One","Two"]}"#).unwrap();
    assert!(matches!(question, Question::SingleSelect { scores, .. } if scores.is_empty()));
}

#[test]
fn evidence_links_are_validated_for_answered_questions() {
    use employee_performance::domain::review_templates::EvidenceLink;

    let mut template = definition();
    template.scoring_enabled = Some(false);
    template.scored_roles.clear();
    let mut question = item(Question::LongText);
    question.scored = false;
    question.evidence_link = EvidenceLink::Required;
    let mut response = Response {
        indicator_id: question.id,
        answer: Answer::LongText("Shipped the project.".into()),
        comment: String::new(),
        evidence_link: None,
    };
    let mut group = category("Evidence", 100, vec![question]);
    group.weight = None;
    template.categories = vec![group];
    let accepted = |template: &Template, response: &Response| {
        score(
            template,
            ReviewerRole::Manager,
            std::slice::from_ref(response),
        )
        .is_ok()
    };
    assert!(!accepted(&template, &response));
    for invalid in [
        "javascript:alert(1)",
        "file:///work",
        "https://user:secret@example.com/report",
        "relative/page",
        "https://example.com/has spaces",
    ] {
        response.evidence_link = Some(invalid.into());
        assert!(!accepted(&template, &response), "{invalid}");
    }
    response.evidence_link = Some("https://example.com/project".into());
    assert!(accepted(&template, &response));
    response.evidence_link = None;
    response.answer = Answer::NotObserved;
    assert!(accepted(&template, &response));
    response.answer = Answer::LongText("Shipped the project.".into());
    template.categories[0].indicators[0].evidence_link = EvidenceLink::Optional;
    assert!(accepted(&template, &response));
    response.evidence_link = Some("https://example.com/project".into());
    assert!(accepted(&template, &response));
    template.categories[0].indicators[0].evidence_link = EvidenceLink::Off;
    assert!(!accepted(&template, &response));
}

#[test]
fn blank_category_weights_use_equal_weights_for_scored_categories() {
    let mut template = definition();
    template.scoring_enabled = Some(true);
    template.scored_roles.clear();
    for category in &mut template.categories {
        category.weight = None;
    }
    let mut notes = item(Question::LongText);
    notes.scored = false;
    notes.required = false;
    template.categories.push(Category {
        id: Uuid::new_v4(),
        name: "Notes".into(),
        weight: None,
        indicators: vec![notes],
    });
    let responses: Vec<_> = template
        .categories
        .iter()
        .flat_map(|category| &category.indicators)
        .zip([
            Answer::Points(Decimal::from(16)),
            Answer::Percentage(Decimal::from(90)),
            Answer::Rating(4),
            Answer::YesNo(false),
        ])
        .map(|(indicator, answer)| Response {
            indicator_id: indicator.id,
            answer,
            comment: String::new(),
            evidence_link: None,
        })
        .collect();
    let Score::Complete {
        categories, total, ..
    } = score(&template, ReviewerRole::Manager, &responses).unwrap()
    else {
        panic!("expected equal category weights");
    };
    assert_eq!(categories.len(), 3);
    assert_eq!(total, Decimal::new(8667, 2));
    template.categories[0].weight = Some(Decimal::from(100));
    assert!(score(&template, ReviewerRole::Manager, &responses).is_err());
}

#[test]
fn indicator_validation_distinguishes_missing_text_from_duplicate_ids() {
    let mut template = definition();
    template.scoring_enabled = Some(true);
    let first = &template.categories[0].indicators[0];
    let second = &template.categories[0].indicators[1];
    assert_eq!(first.name, second.name);
    assert_eq!(first.prompt, second.prompt);
    assert!(validate(&template).is_empty());

    let id = first.id;
    let second = &mut template.categories[0].indicators[1];
    second.id = id;
    second.name.clear();
    second.prompt.clear();
    let issues = validate(&template);
    assert!(issues.iter().any(|issue| issue.field.ends_with(".name")));
    assert!(issues.iter().any(|issue| issue.field.ends_with(".prompt")));
    assert!(
        issues
            .iter()
            .any(|issue| issue.message.contains("ID is duplicated"))
    );
}

#[test]
fn answer_validation_identifies_invalid_points_increment_and_missing_rating_score() {
    let mut template = definition();
    template.categories[0].indicators[0].question = Question::Points {
        maximum: Decimal::from(20),
        increment: Decimal::from(3),
    };
    assert!(validate(&template).iter().any(|issue| {
        issue.field == "categories.0.indicators.0.question.increment"
            && issue.message.contains("divides the maximum points evenly")
    }));

    let mut template = definition();
    let rating = template
        .categories
        .iter_mut()
        .flat_map(|category| &mut category.indicators)
        .find_map(|item| match &mut item.question {
            Question::Rating { levels } => Some(levels),
            _ => None,
        })
        .expect("fixture has a rating question");
    rating[0].score = None;
    assert!(validate(&template).iter().any(|issue| {
        issue.field.ends_with(".question.levels")
            && issue
                .message
                .contains("score out of 100 for every rating level")
    }));
}
