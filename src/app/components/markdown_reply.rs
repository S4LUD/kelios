use super::*;
use ammonia::{Builder, UrlRelative};
use comrak::{Arena, Options, format_html, nodes::NodeValue, parse_document};
use std::{borrow::Cow, collections::HashSet};

#[derive(Clone, PartialEq, Serialize)]
struct ReplyImage {
    url: Option<String>,
    alt: String,
    title: String,
}
#[derive(Clone, PartialEq)]
struct RenderedReply {
    html: String,
    images: Vec<ReplyImage>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum MarkdownAction {
    Link { url: String },
    Image { url: String, request: usize },
}
#[derive(Deserialize)]
struct ImageResponse {
    ok: bool,
    data: Option<String>,
    error: Option<String>,
}

fn options() -> Options<'static> {
    let mut options = Options::default();
    // The GFM dialect's complete extension bundle, handled by the parser.
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    options.extension.footnotes = true;
    options.extension.alerts = true;
    options.extension.description_lists = true;
    options.extension.superscript = true;
    options.extension.subscript = true;
    options.extension.header_id_prefix = Some(String::new());
    // Raw formatting HTML reaches the sanitizer, never the WebView directly.
    options.render.r#unsafe = true;
    options
}
fn image_url(url: &str) -> Option<String> {
    if url.len() > 4096 || url.chars().any(char::is_control) {
        return None;
    }
    let parsed = ammonia::Url::parse(url).ok()?;
    (parsed.scheme() == "https"
        && parsed.host_str().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then(|| parsed.to_string())
}
fn safe_classes(value: &str) -> String {
    value
        .split_ascii_whitespace()
        .filter(|class| {
            matches!(
                *class,
                "footnotes"
                    | "footnote-ref"
                    | "footnote-backref"
                    | "task-list"
                    | "task-list-item"
                    | "markdown-alert"
                    | "markdown-alert-note"
                    | "markdown-alert-tip"
                    | "markdown-alert-important"
                    | "markdown-alert-warning"
                    | "markdown-alert-caution"
            ) || class.strip_prefix("language-").is_some_and(|language| {
                language.len() <= 48
                    && language
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_+-".contains(&c))
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}
struct FragmentLinks(String);
impl<'a> ammonia::UrlRelativeEvaluate<'a> for FragmentLinks {
    fn evaluate<'url>(&self,url:&'url str)->Option<Cow<'url,str>> {
        url.strip_prefix('#').map(|id|Cow::Owned(format!("#{}{id}",self.0)))
    }
}
fn sanitize(html: &str, prefix: &str) -> String {
    let mut builder = Builder::default();
    builder
        .add_tags(&[
            "input", "section", "details", "summary", "kbd", "mark", "sup", "sub",
        ])
        .rm_tags(&["img"])
        .add_generic_attributes(&["id", "class"])
        .add_tag_attributes("span", &["data-kelios-image"])
        .add_tag_attributes("input", &["checked"])
        .add_tag_attributes("th", &["align", "style"])
        .add_tag_attributes("td", &["align", "style"])
        .filter_style_properties(HashSet::from(["text-align"]))
        .set_tag_attribute_value("input", "type", "checkbox")
        .set_tag_attribute_value("input", "disabled", "")
        .url_schemes(HashSet::from(["https", "http", "mailto"]))
        .url_relative(UrlRelative::Custom(Box::new(FragmentLinks(prefix.to_owned()))))
        .id_prefix(Some(prefix))
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(|_tag, attribute, value| {
            if attribute == "class" {
                Some(Cow::Owned(safe_classes(value)))
            } else if attribute == "data-kelios-image" {
                value
                    .parse::<usize>()
                    .ok()
                    .filter(|i| *i < 32)
                    .map(|_| Cow::Borrowed(value))
            } else {
                Some(Cow::Borrowed(value))
            }
        });
    builder.clean(html).to_string()
}
fn fallback(source: &str) -> RenderedReply {
    let text = source.chars().take(65536).collect::<String>();
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    RenderedReply {
        html: format!("<pre>{escaped}</pre>"),
        images: Vec::new(),
    }
}
fn render_reply(source: &str, prefix: &str) -> RenderedReply {
    if source.len() > 65536 {
        return fallback(source);
    }
    let arena = Arena::new();
    let options = options();
    let root = parse_document(&arena, source, &options);
    let nodes = root.descendants().collect::<Vec<_>>();
    if nodes.len() > 8192 {
        return fallback(source);
    }
    let mut images = Vec::new();
    for node in nodes {
        let image = match &node.data.borrow().value {
            NodeValue::Image(image) => Some((image.url.clone(), image.title.clone())),
            _ => None,
        };
        if let Some((url, title)) = image {
            let alt = node
                .descendants()
                .filter_map(|child| match &child.data.borrow().value {
                    NodeValue::Text(text) => Some(text.to_string()),
                    NodeValue::Code(code) => Some(code.literal.clone()),
                    _ => None,
                })
                .collect::<String>();
            let marker = if images.len() < 32 {
                let index = images.len();
                images.push(ReplyImage {
                    url: image_url(&url),
                    alt,
                    title,
                });
                format!("<span data-kelios-image=\"{index}\"></span>")
            } else {
                "<span>Image display limit reached.</span>".into()
            };
            for child in node.children().collect::<Vec<_>>() {
                child.detach();
            }
            node.data.borrow_mut().value = NodeValue::Raw(marker);
        }
    }
    let mut html = String::new();
    if format_html(root, &options, &mut html).is_err() || html.len() > 524288 {
        return fallback(source);
    }
    RenderedReply {
        html: sanitize(&html, prefix),
        images,
    }
}

#[component]
pub(super) fn MarkdownReply(source: String, index: usize) -> Element {
    let prefix = format!("ai-reply-{index}-");
    let rendered = use_memo(use_reactive!(|(source, index)| render_reply(
        &source,
        &format!("ai-reply-{index}-")
    )));
    let mut evaluator = use_signal(|| None::<document::Eval>);
    use_effect(move || {
        let data = rendered.read().clone();
        let previous = *evaluator.peek();
        let current = previous.unwrap_or_else(|| {
            let current = document::eval(include_str!("../../../assets/markdown-reply.js"));
            evaluator.set(Some(current));
            current
        });
        let _ = current
            .send(serde_json::json!({"id":format!("ai-reply-{index}-body"),"images":data.images}));
    });
    use_future(move || async move {
        while evaluator.peek().is_none() {
            next_animation_frame().await;
        }
        let Some(mut current) = *evaluator.peek() else {
            return;
        };
        while let Ok(action) = current.recv::<MarkdownAction>().await {
            match action {
                MarkdownAction::Link { url } => {
                    let args =
                        serde_wasm_bindgen::to_value(&serde_json::json!({"url":url})).unwrap();
                    let _ = invoke("open_ai_markdown_link", args).await;
                }
                MarkdownAction::Image { url, request } => {
                    let receiver = current;
                    spawn(async move {
                        let args =
                            serde_wasm_bindgen::to_value(&serde_json::json!({"url":url})).unwrap();
                        let response = serde_wasm_bindgen::from_value::<ImageResponse>(
                            invoke("load_ai_markdown_image", args).await,
                        );
                        let (data, error) = match response {
                            Ok(value) if value.ok => (value.data, None),
                            Ok(value) => (None, value.error),
                            Err(_) => (None, Some("Image unavailable.".into())),
                        };
                        let _=receiver.send(serde_json::json!({"image_result":{"request":request,"data":data,"error":error}}));
                    });
                }
            }
        }
    });
    use_drop(move || {
        if let Some(current) = *evaluator.peek() {
            let _ = current.send(serde_json::json!({"stop":true}));
        }
    });
    // Only output from the parser + sanitizer is accepted at this HTML boundary.
    rsx! {div {id:"{prefix}body",class:"markdown-body",dangerous_inner_html:rendered.read().html.clone()}}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commonmark_and_full_gfm_share_one_renderer() {
        let source = "# Heading\n\n**bold** *em* ~~gone~~ `inline`\n\n> quote\n\n1. first\n   - nested\n\n- [x] done\n- [ ] next\n\n| Left | Right |\n| :--- | ---: |\n| A | B |\n\nwww.example.com\n\n```rust\nlet x = \"<script>\";\n```\n\n---\n\nFootnote[^1].\n\n[^1]: Details.";
        let result = render_reply(source, "test-");
        for tag in [
            "<h1",
            "<strong>",
            "<em>",
            "<del>",
            "<code",
            "<blockquote>",
            "<ol>",
            "<ul>",
            "<table>",
            "<input",
            "<hr",
        ] {
            assert!(result.html.contains(tag), "missing {tag}");
        }
        assert!(result.html.contains("disabled"));
        assert!(result.html.contains("https://") || result.html.contains("http://"));
        assert!(result.html.contains("&lt;script&gt;"));
        assert!(result.html.contains("id=\"test-"));
    }
    #[test]
    fn unsafe_html_urls_and_ui_spoofing_are_removed() {
        let result = render_reply(
            "<script>evil()</script>\n\n<iframe src='https://tracker.example'></iframe>\n\n<a href='javascript:evil()' onclick='evil()'>bad</a>\n\n<div class='editor-ai-send-icon' id='ai-model-dialog' style='position:fixed'>fake</div>\n\n[local](file:///C:/secret)",
            "safe-",
        );
        for forbidden in [
            "<script",
            "<iframe",
            "javascript:",
            "onclick=",
            "file:///",
            "position:fixed",
            "class=\"editor-ai-send-icon\"",
            "id=\"ai-model-dialog\"",
        ] {
            assert!(!result.html.contains(forbidden), "retained {forbidden}");
        }
    }
    #[test]
    fn images_do_not_fetch_until_the_user_requests_them() {
        let result = render_reply(
            "![Preview](https://example.com/image.png)\n\n<img src='https://tracker.example/pixel'>",
            "safe-",
        );
        assert_eq!(result.images.len(), 1);
        assert_eq!(result.images[0].alt, "Preview");
        assert!(!result.html.contains("<img"));
        assert!(!result.html.contains("src="));
        assert!(result.html.contains("data-kelios-image=\"0\""));
        assert!(image_url("javascript:evil()").is_none());
        assert!(image_url("file:///C:/secret").is_none());
    }
    #[test]
    fn references_escapes_incomplete_code_and_fragment_links_work() {
        let result = render_reply(
            "[guide][ref]\n\n[ref]: https://example.com \"Guide\"\n\n\\*literal\\* &amp;\n\n# Target\n\n[Jump](#target)\n\n```js\n<script>literal",
            "msg-",
        );
        assert!(result.html.contains("href=\"https://example.com"));
        assert!(result.html.contains("href=\"#msg-target\""));
        assert!(result.html.contains("*literal*"));
        assert!(result.html.contains("&lt;script&gt;"));
    }
    #[test]
    fn over_budget_replies_fall_back_to_inert_text() {
        let result = render_reply(&"<script>".repeat(10000), "safe-");
        assert!(result.html.starts_with("<pre>"));
        assert!(!result.html.contains("<script>"));
    }
}
