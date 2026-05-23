use serde_json::json;

use crate::error::SpottyError;

/// Report an error per the CLI contract.
///
/// JSON mode: a single JSON object on stdout.
/// Human mode: a single line on stderr.
pub fn report_error(err: &SpottyError, json: bool) {
    if json {
        let obj = json!({
            "status": "error",
            "code": err.exit_code(),
            "code_name": err.code_name(),
            "message": err.to_string(),
        });
        println!("{}", obj);
    } else {
        eprintln!("error: {}", err);
        if let SpottyError::WritebackFailed { blogger_id, blogger_url, .. } = err {
            // Loud, distinguishable: the user needs these to patch the file.
            eprintln!("    blogger_id  = {}", blogger_id);
            eprintln!("    blogger_url = {}", blogger_url);
            eprintln!("Add these to the front matter manually to avoid a duplicate post on next publish.");
        }
    }
}

/// Verbose logging always goes to stderr so JSON stdout stays parseable.
#[macro_export]
macro_rules! vlog {
    ($ctx:expr, $($arg:tt)*) => {
        if $ctx.verbose {
            eprintln!("[spotty] {}", format!($($arg)*));
        }
    };
}
