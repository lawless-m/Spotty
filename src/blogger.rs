use serde::{Deserialize, Serialize};

use crate::cli::GlobalCtx;
use crate::error::{classify_reqwest, SpottyError, SpottyResult};
use crate::oauth::http_client;
use crate::vlog;

const API_BASE: &str = "https://www.googleapis.com/blogger/v3";

#[derive(Debug, Serialize)]
pub struct NewPost<'a> {
    pub kind: &'static str,
    pub title: &'a str,
    pub content: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<&'a [String]>,
}

#[derive(Debug, Serialize)]
pub struct UpdatePost<'a> {
    pub kind: &'static str,
    pub id: &'a str,
    pub title: &'a str,
    pub content: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<&'a [String]>,
}

#[derive(Debug, Deserialize)]
pub struct PostResponse {
    pub id: String,
    pub url: Option<String>,
    #[serde(default)]
    pub published: Option<String>,
    #[serde(default)]
    pub updated: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub labels: Option<Vec<String>>,
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PostListResponse {
    #[serde(default)]
    pub items: Vec<PostResponse>,
    #[serde(default, rename = "nextPageToken")]
    pub next_page_token: Option<String>,
}

pub struct BloggerClient<'a> {
    pub access_token: String,
    pub blog_id: String,
    pub ctx: &'a GlobalCtx,
}

impl<'a> BloggerClient<'a> {
    pub fn create(&self, post: &NewPost<'_>, is_draft: bool) -> SpottyResult<PostResponse> {
        let url = format!("{}/blogs/{}/posts", API_BASE, self.blog_id);
        vlog!(self.ctx, "POST {} (isDraft={})", url, is_draft);
        let client = http_client()?;
        let resp = client
            .post(&url)
            .query(&[("isDraft", if is_draft { "true" } else { "false" })])
            .bearer_auth(&self.access_token)
            .json(post)
            .send()
            .map_err(classify_reqwest)?;
        handle_response(resp, self.ctx)
    }

    pub fn update(&self, post: &UpdatePost<'_>, is_draft: bool) -> SpottyResult<PostResponse> {
        let url = format!(
            "{}/blogs/{}/posts/{}",
            API_BASE, self.blog_id, post.id
        );
        vlog!(self.ctx, "PUT {}", url);
        let client = http_client()?;
        let resp = client
            .put(&url)
            .bearer_auth(&self.access_token)
            .json(post)
            .send()
            .map_err(classify_reqwest)?;
        let updated: PostResponse = handle_response(resp, self.ctx)?;

        // If the user asked for a draft on update we don't need to do anything
        // — Blogger keeps the existing status. If they didn't, and the post is
        // currently a draft, publish it.
        if !is_draft {
            if matches!(updated.status.as_deref(), Some("DRAFT") | Some("draft")) {
                self.publish_existing(&updated.id)?;
            }
        }
        Ok(updated)
    }

    fn publish_existing(&self, post_id: &str) -> SpottyResult<PostResponse> {
        let url = format!(
            "{}/blogs/{}/posts/{}/publish",
            API_BASE, self.blog_id, post_id
        );
        vlog!(self.ctx, "POST {}", url);
        let client = http_client()?;
        let resp = client
            .post(&url)
            .bearer_auth(&self.access_token)
            .send()
            .map_err(classify_reqwest)?;
        handle_response(resp, self.ctx)
    }

    pub fn list(&self, status: ListStatus, limit: u32) -> SpottyResult<Vec<PostResponse>> {
        let url = format!("{}/blogs/{}/posts", API_BASE, self.blog_id);
        let mut out = Vec::new();
        let mut page_token: Option<String> = None;
        let mut remaining = limit.min(500) as i64;

        loop {
            if remaining <= 0 {
                break;
            }
            let page_size = remaining.min(100);
            let mut query: Vec<(&str, String)> = Vec::new();
            query.push(("maxResults", page_size.to_string()));
            // The Blogger API only supports specific status values; if they
            // ask for "all" we issue two queries (live + draft) and merge.
            // To keep this simple we issue separate queries per status when
            // not "all". For "all" we request without a status filter and
            // fall back to "live" view — but Blogger's default view excludes
            // drafts. So: when caller asks for "all", we make two passes.
            match status {
                ListStatus::Live => {
                    query.push(("status", "LIVE".to_string()));
                }
                ListStatus::Draft => {
                    query.push(("status", "DRAFT".to_string()));
                }
                ListStatus::All => {
                    // Pass: caller wants all. We'll request LIVE in this loop
                    // and then make a separate DRAFT pass below.
                    query.push(("status", "LIVE".to_string()));
                }
            }
            if let Some(t) = &page_token {
                query.push(("pageToken", t.clone()));
            }
            vlog!(self.ctx, "GET {} {:?}", url, query);
            let client = http_client()?;
            let resp = client
                .get(&url)
                .query(&query)
                .bearer_auth(&self.access_token)
                .send()
                .map_err(classify_reqwest)?;
            let list: PostListResponse = handle_response(resp, self.ctx)?;
            let count = list.items.len() as i64;
            out.extend(list.items);
            remaining -= count;
            page_token = list.next_page_token;
            if page_token.is_none() {
                break;
            }
        }

        if matches!(status, ListStatus::All) && remaining > 0 {
            // Second pass for drafts.
            let mut page_token: Option<String> = None;
            loop {
                if remaining <= 0 {
                    break;
                }
                let page_size = remaining.min(100);
                let mut query: Vec<(&str, String)> = Vec::new();
                query.push(("maxResults", page_size.to_string()));
                query.push(("status", "DRAFT".to_string()));
                if let Some(t) = &page_token {
                    query.push(("pageToken", t.clone()));
                }
                vlog!(self.ctx, "GET {} {:?}", url, query);
                let client = http_client()?;
                let resp = client
                    .get(&url)
                    .query(&query)
                    .bearer_auth(&self.access_token)
                    .send()
                    .map_err(classify_reqwest)?;
                let list: PostListResponse = handle_response(resp, self.ctx)?;
                let count = list.items.len() as i64;
                out.extend(list.items);
                remaining -= count;
                page_token = list.next_page_token;
                if page_token.is_none() {
                    break;
                }
            }
        }

        Ok(out)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ListStatus {
    Live,
    Draft,
    All,
}

impl ListStatus {
    pub fn parse(s: &str) -> SpottyResult<Self> {
        match s.to_ascii_lowercase().as_str() {
            "live" => Ok(ListStatus::Live),
            "draft" => Ok(ListStatus::Draft),
            "all" => Ok(ListStatus::All),
            other => Err(SpottyError::Usage(format!(
                "invalid --status '{other}', expected one of: live, draft, all"
            ))),
        }
    }

}

fn handle_response<T: serde::de::DeserializeOwned>(
    resp: reqwest::blocking::Response,
    ctx: &GlobalCtx,
) -> SpottyResult<T> {
    let status = resp.status();
    let text = resp.text().map_err(classify_reqwest)?;
    vlog!(ctx, "response status={} body_bytes={}", status, text.len());
    if status.is_success() {
        serde_json::from_str(&text).map_err(|e| {
            SpottyError::ApiError(format!(
                "Blogger response was not valid JSON: {e}; body: {text}"
            ))
        })
    } else if status == reqwest::StatusCode::UNAUTHORIZED
        || status == reqwest::StatusCode::FORBIDDEN
    {
        Err(SpottyError::AuthFailed(format!(
            "Blogger rejected the access token (HTTP {status}): {text}"
        )))
    } else {
        Err(SpottyError::ApiError(format!(
            "Blogger API returned HTTP {status}: {text}"
        )))
    }
}
