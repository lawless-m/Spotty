use chrono::SecondsFormat;
use serde_json::json;

use crate::blogger::{BloggerClient, NewPost, PostResponse, UpdatePost};
use crate::cli::{GlobalCtx, PublishArgs};
use crate::config::{load_config, load_credentials, paths};
use crate::error::{SpottyError, SpottyResult};
use crate::frontmatter::{read_and_parse, write_back_blogger_metadata};
use crate::markdown;
use crate::oauth;
use crate::vlog;

pub fn run(args: PublishArgs, ctx: &GlobalCtx) -> SpottyResult<()> {
    let paths = paths()?;
    let config = load_config(&paths.config)?;
    let credentials = load_credentials(&paths.credentials)?;

    let blog_id = args.blog_id.clone().unwrap_or_else(|| config.blog_id.clone());

    let parsed = read_and_parse(&args.file)?;
    vlog!(ctx, "parsed front matter title={:?}", parsed.front_matter.title);

    let labels: Vec<String> = match &parsed.front_matter.labels {
        Some(ls) => ls.clone(),
        None => config.default_labels.clone(),
    };

    let html = markdown::render(parsed.body());

    let access_token = oauth::refresh_access_token(
        &credentials.client_id,
        &credentials.client_secret,
        &credentials.refresh_token,
        ctx,
    )?;
    let client = BloggerClient {
        access_token,
        blog_id,
        ctx,
    };

    let labels_ref: Option<&[String]> = if labels.is_empty() {
        None
    } else {
        Some(labels.as_slice())
    };

    match parsed.front_matter.blogger_id.clone() {
        None => {
            // Create.
            let new_post = NewPost {
                kind: "blogger#post",
                title: &parsed.front_matter.title,
                content: &html,
                labels: labels_ref,
            };
            let created = client.create(&new_post, args.draft)?;
            handle_create_writeback(&parsed, &created, args.draft, ctx)
        }
        Some(id) => {
            // Update.
            let update_post = UpdatePost {
                kind: "blogger#post",
                id: &id,
                title: &parsed.front_matter.title,
                content: &html,
                labels: labels_ref,
            };
            let updated = client.update(&update_post, args.draft)?;
            emit_publish_ok(
                "updated",
                &updated.id,
                updated.url.as_deref().unwrap_or(""),
                &parsed.front_matter.title,
                args.draft,
                ctx,
            );
            Ok(())
        }
    }
}

fn handle_create_writeback(
    parsed: &crate::frontmatter::ParsedFile,
    created: &PostResponse,
    is_draft: bool,
    ctx: &GlobalCtx,
) -> SpottyResult<()> {
    let url = created.url.clone().unwrap_or_default();
    let published_at = created
        .published
        .clone()
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));
    vlog!(
        ctx,
        "created post id={} url={} published_at={}",
        created.id,
        url,
        published_at
    );
    match write_back_blogger_metadata(parsed, &created.id, &url, &published_at) {
        Ok(()) => {
            emit_publish_ok(
                "created",
                &created.id,
                &url,
                &parsed.front_matter.title,
                is_draft,
                ctx,
            );
            Ok(())
        }
        Err(e) => Err(SpottyError::WritebackFailed {
            blogger_id: created.id.clone(),
            blogger_url: url,
            message: format!("{e}"),
        }),
    }
}

fn emit_publish_ok(
    action: &str,
    blogger_id: &str,
    blogger_url: &str,
    title: &str,
    is_draft: bool,
    ctx: &GlobalCtx,
) {
    if ctx.json {
        let obj = json!({
            "status": "ok",
            "action": action,
            "blogger_id": blogger_id,
            "blogger_url": blogger_url,
            "title": title,
            "is_draft": is_draft,
        });
        println!("{}", obj);
    } else {
        let label = if is_draft { "Drafted" } else { "Published" };
        let action_word = match action {
            "created" => "",
            "updated" => "(updated) ",
            _ => "",
        };
        println!("{label}: {action_word}{title} -> {blogger_url}");
    }
}
