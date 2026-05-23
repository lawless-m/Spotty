use serde_json::json;

use crate::blogger::{BloggerClient, ListStatus};
use crate::cli::{GlobalCtx, ListArgs};
use crate::config::{load_config, load_credentials, paths};
use crate::error::{SpottyError, SpottyResult};
use crate::oauth;

pub fn run(args: ListArgs, ctx: &GlobalCtx) -> SpottyResult<()> {
    if args.limit == 0 {
        return Err(SpottyError::Usage(
            "--limit must be at least 1".into(),
        ));
    }
    if args.limit > 500 {
        return Err(SpottyError::Usage(
            "--limit may not exceed 500".into(),
        ));
    }

    let paths = paths()?;
    let config = load_config(&paths.config)?;
    let credentials = load_credentials(&paths.credentials)?;
    let blog_id = args.blog_id.clone().unwrap_or(config.blog_id);

    let status = ListStatus::parse(&args.status)?;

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
    let posts = client.list(status, args.limit)?;

    if ctx.json {
        let arr: Vec<_> = posts
            .iter()
            .map(|p| {
                json!({
                    "blogger_id": p.id,
                    "title": p.title.clone().unwrap_or_default(),
                    "status": display_status(p.status.as_deref()),
                    "published_at": p.published.clone().unwrap_or_default(),
                    "updated_at": p.updated.clone().unwrap_or_default(),
                    "url": p.url.clone().unwrap_or_default(),
                    "labels": p.labels.clone().unwrap_or_default(),
                })
            })
            .collect();
        let obj = json!({
            "status": "ok",
            "posts": arr,
        });
        println!("{}", obj);
    } else {
        if posts.is_empty() {
            println!("(no posts)");
        } else {
            for p in &posts {
                println!(
                    "{:>20}  {:<6}  {:<25}  {}",
                    p.id,
                    display_status(p.status.as_deref()),
                    p.published.clone().unwrap_or_default(),
                    p.title.clone().unwrap_or_default(),
                );
            }
        }
    }
    Ok(())
}

fn display_status(s: Option<&str>) -> &str {
    match s {
        Some(v) if v.eq_ignore_ascii_case("LIVE") => "live",
        Some(v) if v.eq_ignore_ascii_case("DRAFT") => "draft",
        Some(v) if v.eq_ignore_ascii_case("SCHEDULED") => "scheduled",
        Some(_) => "unknown",
        None => "",
    }
}
