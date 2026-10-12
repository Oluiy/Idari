//! Tests for `query/html_handlers.rs`.

use super::{called_names, handler_code};

#[test]
fn event_attributes_and_javascript_urls() {
    let html = r#"<button class="x" onclick="loadMoreFeed()">More</button>
            <form onsubmit='return save(event, tidy(1))'></form>
            <a href="javascript:openPanel()">Open</a>
            <a href="/docs">Docs</a> <p title="call(me)">no</p>"#;
    let names: Vec<String> = handler_code(html)
        .into_iter()
        .flat_map(called_names)
        .collect();
    assert_eq!(names, ["loadMoreFeed", "save", "tidy", "openPanel"]);
}
