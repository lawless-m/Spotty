use std::io::{self, BufRead, Write};
use std::time::Duration;

use serde::Deserialize;

use crate::cli::GlobalCtx;
use crate::error::{classify_reqwest, SpottyError, SpottyResult};
use crate::vlog;

pub const BLOGGER_SCOPE: &str = "https://www.googleapis.com/auth/blogger";
pub const AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
/// We use the localhost redirect URI shape Google still supports for desktop
/// apps. The user copies the `code` parameter out of the redirected URL and
/// pastes it back on stdin. (The deprecated OOB urn:ietf:wg:oauth:2.0:oob
/// flow is no longer accepted for new clients.)
pub const REDIRECT_URI: &str = "http://localhost";

/// Build the consent URL the user opens in their browser during `spotty init`.
pub fn build_auth_url(client_id: &str) -> String {
    let mut u = url::Url::parse(AUTH_ENDPOINT).expect("auth endpoint is valid");
    u.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", REDIRECT_URI)
        .append_pair("response_type", "code")
        .append_pair("scope", BLOGGER_SCOPE)
        .append_pair("access_type", "offline")
        .append_pair("prompt", "consent");
    u.into()
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenErrorResponse {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

/// Exchange an authorization code for a refresh token.
pub fn exchange_code(
    client_id: &str,
    client_secret: &str,
    code: &str,
    ctx: &GlobalCtx,
) -> SpottyResult<String> {
    vlog!(ctx, "exchanging authorization code for refresh token");
    let client = http_client()?;
    let resp = client
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code", code),
            ("grant_type", "authorization_code"),
            ("redirect_uri", REDIRECT_URI),
        ])
        .send()
        .map_err(classify_reqwest)?;

    let status = resp.status();
    let text = resp.text().map_err(classify_reqwest)?;

    if !status.is_success() {
        return Err(decode_token_error(&text, status));
    }

    let tok: TokenResponse = serde_json::from_str(&text).map_err(|e| {
        SpottyError::AuthFailed(format!("token response was not valid JSON: {e}"))
    })?;
    tok.refresh_token.ok_or_else(|| {
        SpottyError::AuthFailed(
            "Google did not return a refresh_token. Re-run init with a fresh consent screen (the user may have previously granted consent)."
                .into(),
        )
    })
}

/// Use the refresh token to obtain a new access token.
pub fn refresh_access_token(
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
    ctx: &GlobalCtx,
) -> SpottyResult<String> {
    vlog!(ctx, "refreshing access token");
    let client = http_client()?;
    let resp = client
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .map_err(classify_reqwest)?;

    let status = resp.status();
    let text = resp.text().map_err(classify_reqwest)?;

    if !status.is_success() {
        return Err(decode_token_error(&text, status));
    }
    let tok: TokenResponse = serde_json::from_str(&text).map_err(|e| {
        SpottyError::AuthFailed(format!("token response was not valid JSON: {e}"))
    })?;
    Ok(tok.access_token)
}

fn decode_token_error(body: &str, status: reqwest::StatusCode) -> SpottyError {
    if let Ok(err) = serde_json::from_str::<TokenErrorResponse>(body) {
        let msg = match err.error_description {
            Some(d) => format!("{}: {}", err.error, d),
            None => err.error.clone(),
        };
        // invalid_grant typically means the refresh token is revoked or the
        // code is wrong/expired.
        if err.error == "invalid_grant" || err.error == "invalid_client" {
            return SpottyError::AuthFailed(msg);
        }
        SpottyError::AuthFailed(format!("token endpoint returned HTTP {status}: {msg}"))
    } else {
        SpottyError::AuthFailed(format!(
            "token endpoint returned HTTP {status} with non-JSON body: {body}"
        ))
    }
}

pub fn http_client() -> SpottyResult<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("spotty/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| SpottyError::Generic(format!("could not build HTTP client: {e}")))
}

/// Read the authorization code from stdin. The only interactive moment in the
/// whole tool — only called from `spotty init`.
pub fn read_authorization_code() -> SpottyResult<String> {
    let stderr = io::stderr();
    {
        let mut s = stderr.lock();
        let _ = writeln!(s, "Paste the authorization code from your browser and press Enter:");
        let _ = s.flush();
    }
    let mut line = String::new();
    let stdin = io::stdin();
    stdin.lock().read_line(&mut line).map_err(|e| {
        SpottyError::Generic(format!("could not read authorization code from stdin: {e}"))
    })?;
    let code = line.trim().to_string();
    if code.is_empty() {
        return Err(SpottyError::Usage(
            "no authorization code provided on stdin".into(),
        ));
    }
    Ok(code)
}
