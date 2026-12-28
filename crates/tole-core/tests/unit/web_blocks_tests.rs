//! Block edges of an HTML page in its text (#1519). Included by
//! `src/web/blocks.rs`. The built-in lane's converter is covered by
//! `crates/tole-cli/tests/unit_outbound/web_builtin.rs`.

use super::super::html_to_text;
use super::*;

/// The blocks the direct lane's converter gives.
fn blocks(html: &str) -> Vec<String> {
    let text = with_blocks(html, html_to_text);
    assert!(text.ends_with('\n') && !text.contains(EDGE), "{text:?}");
    let body = text.trim_end();
    body.split("\n\n").map(str::to_string).collect()
}

#[test]
fn each_block_is_a_paragraph_and_inline_tags_are_not() {
    let html = "<title>T</title><h1>Head</h1><p>one <b>two</b> three\n\n four</p>\
        <ul><li>a<li>b</ul>tail<div>x<div>y</div>z</div><P CLASS=q>up</P>";
    let want = [
        "T",
        "Head",
        "one two three four",
        "a",
        "b",
        "tail",
        "x",
        "y",
        "z",
        "up",
    ];
    assert_eq!(blocks(html), want);
}

#[test]
fn a_row_is_a_block_and_its_cells_are_apart() {
    let html = "before<table><thead><tr><th>Year<th>Growth</thead><tbody><tr>\n<td>2023</td>\
        <td>14%</td></tr><tr><td>2024</td><td>9%</td></tr></table>after";
    assert_eq!(
        blocks(html),
        ["before", "Year Growth", "2023 14%", "2024 9%", "after"]
    );
}

#[test]
fn one_br_is_a_space_and_two_are_an_edge() {
    let html = "a<br>b<br/> <BR>c<br>d<hr>e<br>&nbsp;<!-- x --></b><br>f";
    assert_eq!(blocks(html), ["a b", "c d", "e", "f"]);
}

#[test]
fn tags_in_comments_scripts_and_attributes_are_no_edges() {
    let html = "one <!-- <p> --> two <script>\"<p><!--\"</script> three <a title=\"<p>\">four</a>\
        <p title='a > b'>five</p> 1 < 2 <3";
    let marked = mark(html);
    assert_eq!(marked.replace(EDGE, ""), html);
    // after the whole start tag and before the end tag, nowhere else
    assert_eq!(marked.matches(EDGE).count(), 2);
    assert!(marked.contains(&format!("<p title='a > b'>{EDGE}five{EDGE}</p>")));
}

#[test]
fn an_odd_quote_or_comment_hides_no_later_edge() {
    let edges = |html: &str| mark(html).matches(EDGE).count();
    assert_eq!(edges("<p x=a=\"b>c</p> \"d\" <p>"), 3);
    assert_eq!(edges("<p x=\"a>c</p><p>"), 3);
    assert_eq!(edges("<p x=>c</p>"), 2);
    assert_eq!(edges("<!-- <p> --!><p>c</p><!--><p>"), 3);
}

#[test]
fn a_text_with_no_edge_stays_flattened() {
    let html = "<span>one</span> <span>two</span>";
    assert_eq!(with_blocks(html, html_to_text), html_to_text(html));
}

#[test]
fn markers_that_change_what_the_converter_says_are_not_used() {
    // a converter that drops a word when a marker stands before it
    let convert = |h: &str| h.replace(&format!("{EDGE}two"), "");
    assert_eq!(with_blocks("<p>two</p>", convert), "<p>two</p>");
}

#[test]
fn broken_markup_is_passed_on_whole() {
    let cases = [
        "",
        "<",
        "a<",
        "a</",
        "a<p",
        "<p>é«<p title=\"x>b",
        "a<!-- b",
        "a<script>b",
    ];
    for html in cases {
        assert_eq!(mark(html).replace(EDGE, ""), html);
        let words = |t: &str| t.split_whitespace().collect::<String>();
        let text = with_blocks(html, html_to_text);
        assert_eq!(words(&text), words(&html_to_text(html)), "{html}");
    }
    // one pass over the page: these finish at once
    let units = [
        "<",
        "<p a=\"",
        "<p a='",
        "<p a=b=\"",
        "<!--",
        "<!-- >",
        "<script>",
        "<p>",
        "<br>",
        "= \"",
        "<p =   ",
    ];
    for unit in units {
        let html = unit.repeat(512 * 1024 / unit.len());
        assert!(mark(&html).len() >= html.len());
    }
}
