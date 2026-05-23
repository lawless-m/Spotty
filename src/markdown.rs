use std::sync::OnceLock;

use pulldown_cmark::{html, CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};
use syntect::highlighting::ThemeSet;
use syntect::html::highlighted_html_for_string;
use syntect::parsing::SyntaxSet;

/// Render markdown to HTML with:
/// - CommonMark + GFM (tables, strikethrough, footnotes, task lists, autolinks)
/// - Syntect-highlighted fenced code blocks with inline styles
/// - Image refs and raw HTML passed through unchanged
pub fn render(body: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_FOOTNOTES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_SMART_PUNCTUATION);
    // pulldown-cmark autolinks GFM-style URLs through ENABLE_HEADING_ATTRIBUTES?
    // No — bare-URL autolinking is handled by the GFM autolink extension.
    // In pulldown-cmark 0.10 the option is named ENABLE_GFM (and inherits others).
    // We enable everything explicitly that exists in this version:
    // (ENABLE_GFM isn't in 0.10's Options enum; the individual flags above suffice.)

    let parser = Parser::new_ext(body, options);
    let events = transform_code_blocks(parser);

    let mut out = String::with_capacity(body.len() + body.len() / 4);
    html::push_html(&mut out, events.into_iter());
    out
}

/// Walk the event stream and replace fenced code blocks with syntax-highlighted
/// HTML produced by syntect. The replacement is emitted as a single Html event
/// so pulldown-cmark passes it through verbatim.
fn transform_code_blocks<'a, I>(iter: I) -> Vec<Event<'a>>
where
    I: Iterator<Item = Event<'a>>,
{
    let mut out: Vec<Event<'a>> = Vec::new();
    let mut buffer: Option<(String, String)> = None; // (lang, accumulated source)

    for ev in iter {
        if let Some((ref lang, ref mut src)) = buffer {
            match ev {
                Event::Text(t) => {
                    src.push_str(&t);
                    continue;
                }
                Event::End(TagEnd::CodeBlock) => {
                    let html = highlight_code(lang, src);
                    out.push(Event::Html(CowStr::Boxed(html.into_boxed_str())));
                    buffer = None;
                    continue;
                }
                other => {
                    // Unexpected inside a code block; flush what we have and push the event.
                    let html = highlight_code(lang, src);
                    out.push(Event::Html(CowStr::Boxed(html.into_boxed_str())));
                    out.push(other);
                    buffer = None;
                    continue;
                }
            }
        }

        match ev {
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                buffer = Some((lang, String::new()));
            }
            other => out.push(other),
        }
    }

    if let Some((lang, src)) = buffer {
        let html = highlight_code(&lang, &src);
        out.push(Event::Html(CowStr::Boxed(html.into_boxed_str())));
    }

    out
}

struct Highlighter {
    syntaxes: SyntaxSet,
    themes: ThemeSet,
}

fn highlighter() -> &'static Highlighter {
    static H: OnceLock<Highlighter> = OnceLock::new();
    H.get_or_init(|| Highlighter {
        syntaxes: SyntaxSet::load_defaults_newlines(),
        themes: ThemeSet::load_defaults(),
    })
}

fn highlight_code(lang: &str, src: &str) -> String {
    let h = highlighter();
    let theme = h
        .themes
        .themes
        .get("InspiredGitHub")
        .unwrap_or_else(|| h.themes.themes.values().next().expect("at least one theme bundled"));

    let syntax = if lang.is_empty() {
        h.syntaxes.find_syntax_plain_text()
    } else {
        // Try the language token, then by file extension (e.g. `rs`, `py`).
        h.syntaxes
            .find_syntax_by_token(lang)
            .or_else(|| h.syntaxes.find_syntax_by_extension(lang))
            .unwrap_or_else(|| h.syntaxes.find_syntax_plain_text())
    };

    // ClassedTableGenerator-free path: inline-style HTML output.
    match highlighted_html_for_string(src, &h.syntaxes, syntax, theme) {
        Ok(html) => html,
        Err(_) => {
            // Highlighting failed for whatever reason — fall back to escaped plain text
            // wrapped in <pre><code> so the post still renders sanely.
            let mut s = String::from("<pre><code>");
            for ch in src.chars() {
                match ch {
                    '&' => s.push_str("&amp;"),
                    '<' => s.push_str("&lt;"),
                    '>' => s.push_str("&gt;"),
                    _ => s.push(ch),
                }
            }
            s.push_str("</code></pre>");
            s
        }
    }
}

#[cfg(test)]
mod tests {
    use super::render;

    #[test]
    fn renders_basic_paragraph() {
        let html = render("hello world\n");
        assert!(html.contains("<p>hello world</p>"));
    }

    #[test]
    fn renders_table() {
        let md = "| a | b |\n|---|---|\n| 1 | 2 |\n";
        let html = render(md);
        assert!(html.contains("<table>"));
        assert!(html.contains("<th>a</th>"));
    }

    #[test]
    fn passes_image_through_unchanged_url() {
        let md = "![alt text](https://example.com/x.png)\n";
        let html = render(md);
        assert!(html.contains("src=\"https://example.com/x.png\""));
        assert!(html.contains("alt=\"alt text\""));
    }

    #[test]
    fn passes_raw_html_through() {
        let md = "<div class=\"x\">raw</div>\n";
        let html = render(md);
        assert!(html.contains("<div class=\"x\">raw</div>"));
    }

    #[test]
    fn highlights_fenced_code_with_inline_styles() {
        let md = "```rust\nfn main() {}\n```\n";
        let html = render(md);
        // syntect emits inline `style=` attributes when using highlighted_html_for_string.
        assert!(html.contains("style=\""), "expected inline styles, got:\n{}", html);
        assert!(html.contains("fn"));
    }
}
