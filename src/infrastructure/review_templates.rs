use sqlx::{PgPool, Postgres, Transaction, types::Json};
use uuid::Uuid;

use crate::{
    application::{
        access::CompanyContext,
        review_templates::{Change, RatingScale, ReviewTemplatesRepository, TemplateRecord},
        reviews::{ReviewError as Error, authorize},
    },
    domain::review_templates::{RatingLevel, Template, ValidationIssue, validate, validate_levels},
};

pub struct PostgresReviewTemplates {
    pool: PgPool,
}

impl PostgresReviewTemplates {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(sqlx::FromRow)]
struct VersionRow {
    id: Uuid,
    revision: i64,
    archived: bool,
    version: i32,
    draft: bool,
    definition: Json<Template>,
}

impl From<VersionRow> for TemplateRecord {
    fn from(row: VersionRow) -> Self {
        Self {
            id: row.id,
            revision: row.revision,
            archived: row.archived,
            version: row.version,
            draft: row.draft,
            definition: row.definition.0,
        }
    }
}

async fn locked_template(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    id: Uuid,
) -> Result<VersionRow, Error> {
    Ok(sqlx::query_as(
        "SELECT t.id,t.revision,t.archived,v.version,(v.published_at IS NULL) AS draft,v.definition
         FROM review_templates t JOIN LATERAL (
             SELECT * FROM review_template_versions v WHERE v.company_id=t.company_id AND v.template_id=t.id
             ORDER BY version DESC LIMIT 1
         ) v ON true WHERE t.company_id=$1 AND t.id=$2 FOR UPDATE OF t",
    ).bind(company).bind(id).fetch_optional(&mut **tx).await?.ok_or(Error::NotFound)?)
}

async fn insert_version(
    tx: &mut Transaction<'_, Postgres>,
    company: Uuid,
    id: Uuid,
    version: i32,
    definition: Template,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO review_template_versions(company_id,template_id,version,definition) VALUES($1,$2,$3,$4)")
        .bind(company).bind(id).bind(version).bind(Json(definition)).execute(&mut **tx).await?;
    Ok(())
}

fn check_draft(definition: &Template) -> Result<(), Error> {
    if definition.name.trim().is_empty() || definition.name.chars().count() > 120 {
        return Err(Error::Invalid(vec![ValidationIssue {
            field: "name".into(),
            message: "Enter a name of up to 120 characters.",
        }]));
    }
    Ok(())
}

impl ReviewTemplatesRepository for PostgresReviewTemplates {
    async fn templates(
        &self,
        actor: &CompanyContext,
        offset: u32,
    ) -> Result<Vec<TemplateRecord>, Error> {
        authorize(actor)?;
        let rows = sqlx::query_as::<_,VersionRow>(
            "SELECT t.id,t.revision,t.archived,v.version,(v.published_at IS NULL) AS draft,v.definition
             FROM review_templates t JOIN LATERAL (
                 SELECT * FROM review_template_versions v WHERE v.company_id=t.company_id AND v.template_id=t.id
                 ORDER BY version DESC LIMIT 1
             ) v ON true WHERE t.company_id=$1 ORDER BY t.archived,t.updated_at DESC,t.id LIMIT 51 OFFSET $2",
        ).bind(actor.company_id).bind(i64::from(offset)).fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn template(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        version: Option<i32>,
    ) -> Result<TemplateRecord, Error> {
        authorize(actor)?;
        let row = sqlx::query_as::<_,VersionRow>(
            "SELECT t.id,t.revision,t.archived,v.version,(v.published_at IS NULL) AS draft,v.definition
             FROM review_templates t JOIN review_template_versions v ON v.company_id=t.company_id AND v.template_id=t.id
             WHERE t.company_id=$1 AND t.id=$2 AND ($3::integer IS NULL OR v.version=$3)
             ORDER BY v.version DESC LIMIT 1",
        ).bind(actor.company_id).bind(id).bind(version).fetch_optional(&self.pool).await?.ok_or(Error::NotFound)?;
        Ok(row.into())
    }

    async fn create_template(
        &self,
        actor: &CompanyContext,
        definition: Template,
    ) -> Result<Uuid, Error> {
        authorize(actor)?;
        check_draft(&definition)?;
        let id = Uuid::new_v4();
        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO review_templates(id,company_id) VALUES($1,$2)")
            .bind(id)
            .bind(actor.company_id)
            .execute(&mut *tx)
            .await?;
        insert_version(&mut tx, actor.company_id, id, 1, definition).await?;
        tx.commit().await?;
        Ok(id)
    }

    async fn change_template(
        &self,
        actor: &CompanyContext,
        id: Uuid,
        revision: i64,
        change: Change,
    ) -> Result<(), Error> {
        authorize(actor)?;
        let company = actor.company_id;
        let mut tx = self.pool.begin().await?;
        let row = locked_template(&mut tx, company, id).await?;
        if row.revision != revision || row.archived {
            return Err(Error::Conflict);
        }
        match change {
            Change::Save(definition) if row.draft => {
                check_draft(&definition)?;
                sqlx::query("UPDATE review_template_versions SET definition=$4 WHERE company_id=$1 AND template_id=$2 AND version=$3")
                    .bind(company).bind(id).bind(row.version).bind(Json(definition)).execute(&mut *tx).await?;
            }
            Change::Publish if row.draft => {
                let issues = validate(&row.definition.0);
                if !issues.is_empty() {
                    return Err(Error::Invalid(issues));
                }
                sqlx::query("UPDATE review_template_versions SET published_at=now() WHERE company_id=$1 AND template_id=$2 AND version=$3")
                    .bind(company).bind(id).bind(row.version).execute(&mut *tx).await?;
            }
            Change::NewDraft if !row.draft => {
                insert_version(
                    &mut tx,
                    company,
                    id,
                    row.version.checked_add(1).ok_or(Error::Conflict)?,
                    row.definition.0,
                )
                .await?;
            }
            Change::Archive => {
                sqlx::query(
                    "UPDATE review_templates SET archived=true WHERE company_id=$1 AND id=$2",
                )
                .bind(company)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            _ => return Err(Error::Conflict),
        }
        sqlx::query("UPDATE review_templates SET revision=revision+1,updated_at=now() WHERE company_id=$1 AND id=$2")
            .bind(company).bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn rating_scales(&self, actor: &CompanyContext) -> Result<Vec<RatingScale>, Error> {
        authorize(actor)?;
        let rows=sqlx::query_as::<_,(Uuid,String,Json<Vec<RatingLevel>>,i64)>(
            "SELECT id,name,levels,revision FROM review_rating_scales WHERE company_id=$1 ORDER BY lower(name),id",
        ).bind(actor.company_id).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, Json(levels), revision)| RatingScale {
                id,
                name,
                levels,
                revision,
            })
            .collect())
    }

    async fn save_rating_scale(
        &self,
        actor: &CompanyContext,
        existing: Option<(Uuid, i64)>,
        name: String,
        levels: Vec<RatingLevel>,
    ) -> Result<Uuid, Error> {
        authorize(actor)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 || !validate_levels(&levels, false) {
            return Err(Error::Invalid(vec![ValidationIssue {
                field: "levels".into(),
                message: "Enter a scale name and at least two valid rating levels.",
            }]));
        }
        let id = if let Some((id, revision)) = existing {
            let updated=sqlx::query("UPDATE review_rating_scales SET name=$4,levels=$5,revision=revision+1 WHERE company_id=$1 AND id=$2 AND revision=$3")
                .bind(actor.company_id).bind(id).bind(revision).bind(name).bind(Json(levels)).execute(&self.pool).await?;
            if updated.rows_affected() == 0 {
                return Err(Error::Conflict);
            }
            id
        } else {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO review_rating_scales(id,company_id,name,levels) VALUES($1,$2,$3,$4)",
            )
            .bind(id)
            .bind(actor.company_id)
            .bind(name)
            .bind(Json(levels))
            .execute(&self.pool)
            .await?;
            id
        };
        Ok(id)
    }
}
