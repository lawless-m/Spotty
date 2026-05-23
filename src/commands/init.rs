use serde_json::json;

use crate::cli::{GlobalCtx, InitArgs};
use crate::config::{paths, write_config, write_credentials, Config, Credentials};
use crate::error::SpottyResult;
use crate::oauth;
use crate::vlog;

pub fn run(args: InitArgs, ctx: &GlobalCtx) -> SpottyResult<()> {
    let paths = paths()?;
    vlog!(ctx, "config dir = {}", paths.dir.display());

    // 1. Write the config file with the supplied blog id (and default empty labels).
    let config = Config {
        blog_id: args.blog_id.clone(),
        default_labels: Vec::new(),
    };
    write_config(&paths.config, &config)?;
    vlog!(ctx, "wrote config to {}", paths.config.display());

    // 2. Print the authorization URL. Per the CLI contract: stdout in human
    //    mode, stderr in JSON mode (so the eventual JSON is alone on stdout).
    let auth_url = oauth::build_auth_url(&args.client_id);
    if ctx.json {
        eprintln!("Open this URL in a browser to authorize Spotty:");
        eprintln!("{}", auth_url);
    } else {
        println!("Open this URL in a browser to authorize Spotty:");
        println!("{}", auth_url);
        println!();
        println!(
            "When the browser redirects to {} you will see a 'site can't be reached' page.",
            oauth::REDIRECT_URI
        );
        println!("Copy the `code` value from the URL bar and paste it below.");
    }

    // 3. Read the authorization code from stdin.
    let code = oauth::read_authorization_code()?;

    // 4. Exchange for a refresh token.
    let refresh_token = oauth::exchange_code(&args.client_id, &args.client_secret, &code, ctx)?;

    // 5. Write credentials with 0600 permissions on Unix.
    let creds = Credentials {
        client_id: args.client_id.clone(),
        client_secret: args.client_secret.clone(),
        refresh_token,
    };
    write_credentials(&paths.credentials, &creds)?;
    vlog!(
        ctx,
        "wrote credentials to {}",
        paths.credentials.display()
    );

    // 6. Report success.
    if ctx.json {
        let obj = json!({
            "status": "ok",
            "config_path": paths.config.display().to_string(),
            "credentials_path": paths.credentials.display().to_string(),
            "blog_id": args.blog_id,
        });
        println!("{}", obj);
    } else {
        println!("Initialised. Blog ID: {}", args.blog_id);
        println!("  config:      {}", paths.config.display());
        println!("  credentials: {}", paths.credentials.display());
    }
    Ok(())
}
