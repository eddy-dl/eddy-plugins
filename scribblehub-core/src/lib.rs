//! Scribble Hub (scribblehub.com): a series page (`/series/<id>/<slug>/`)
//! carries its details and only its latest chapters; the full table of
//! contents comes from `admin-ajax.php?action=wi_getreleases_pagination`
//! with the page's `input#mypostid`. TOC rows (`.toc_w`) carry their
//! place in an `order` attribute. A chapter's text is `div.chp_raw`.
//! Pure parsing plus a synchronous fetch trait, so the same code runs
//! natively and as Eddy's WASM plugin.

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};

/// Fetches pages for the parser (Eddy's host fetch).
pub trait Fetch {
    fn text(&self, url: &str) -> Result<String, String>;
    fn post(&self, url: &str, content_type: &str, body: &[u8], referer: Option<&str>) -> Result<Vec<u8>, String>;
}

/// A chapter as the plugin reports it (the host maps it to its own).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChapterOut {
    pub url: String,
    pub title: String,
    pub volume: Option<String>,
    pub locked: bool,
}

/// A book as the plugin reports it. `description` is still HTML (the
/// host cleans it, resolving its links against `url`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BookOut {
    pub id: String,
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    pub tags: Vec<String>,
    pub description: Option<String>,
    pub covers: Vec<String>,
    pub language: Option<String>,
    pub chapters: Vec<ChapterOut>,
}

/// A series link's (numeric id, slug): `/series/<id>/<slug>/`, or a
/// chapter's `/read/<id>-<slug>/chapter/<cid>/`.
pub fn book_ref(url: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.trim_start_matches("www.").to_lowercase();
    if host != "scribblehub.com" {
        return None;
    }
    let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    match segments.first().copied()? {
        "series" => {
            let id = segments.get(1)?.to_string();
            let slug = segments.get(2)?.to_string();
            id.bytes().all(|b| b.is_ascii_digit()).then_some((id, slug))
        }
        "read" => {
            let head = segments.get(1)?;
            let (id, slug) = head.split_once('-')?;
            (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) && !slug.is_empty()).then(|| (id.to_string(), slug.to_string()))
        }
        _ => None,
    }
}

/// Whether `url` is a Scribble Hub series (or chapter) link.
pub fn is_book_url(url: &str) -> bool {
    book_ref(url).is_some()
}

/// Reads a series through `fetch`: its page, then the full TOC.
pub fn book<F: Fetch>(f: &F, url: &str) -> Result<BookOut, String> {
    let (id, slug) = book_ref(url).ok_or("Not a Scribble Hub series link")?;
    let page_url = format!("https://www.scribblehub.com/series/{id}/{slug}");
    let html = f.text(&format!("{page_url}/"))?;
    // The full table of contents (the page lists only the latest).
    let toc_html = {
        let page = Html::parse_document(&html);
        let sel = Selector::parse("input#mypostid").unwrap();
        let novel_id = page.select(&sel).next().and_then(|el| el.attr("value")).unwrap_or_default().to_string();
        if novel_id.is_empty() {
            String::new()
        } else {
            let body = format!("action=wi_getreleases_pagination&pagenum=-1&mypostid={novel_id}").into_bytes();
            f.post(
                "https://www.scribblehub.com/wp-admin/admin-ajax.php",
                "application/x-www-form-urlencoded; charset=UTF-8",
                &body,
                Some(&page_url),
            )
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
        }
    };
    parse_book_parts(&id, &page_url, &html, &toc_html)
}

/// The series from its page and its full-TOC HTML (for tests).
pub fn parse_book_parts(id: &str, page_url: &str, html: &str, toc_html: &str) -> Result<BookOut, String> {
    let page = Html::parse_document(html);
    let first = |css: &str| Selector::parse(css).ok().and_then(|sel| page.select(&sel).next());
    let text_of = |css: &str| first(css).map(|e| e.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty());
    let title = text_of(".fic_title").ok_or("No book on this page")?;
    let base = url::Url::parse(page_url).ok();
    let covers = first(".fic_image > img")
        .and_then(|img| img.attr("src"))
        .and_then(|src| base.as_ref()?.join(src.trim()).ok().map(|u| u.to_string()))
        .into_iter()
        .collect();
    let tags = Selector::parse(".fic_genre")
        .map(|sel| page.select(&sel).map(|e| e.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty()).collect())
        .unwrap_or_default();
    let description = first(".wi_fic_desc").map(|el| el.inner_html());
    let language = first("html").and_then(|h| h.attr("lang")).map(str::to_string);

    let from_page = toc_chapters(html, page_url);
    let from_toc = toc_chapters(toc_html, page_url);
    let chapters = if from_toc.len() > from_page.len() { from_toc } else { from_page };
    if chapters.is_empty() {
        return Err("This book has no chapters (or the page changed)".to_string());
    }
    Ok(BookOut {
        id: id.to_string(),
        url: page_url.to_string(),
        title,
        author: text_of(".auth_name_fic"),
        tags,
        description,
        covers,
        language,
        chapters,
    })
}

/// A TOC's chapters (`order` attribute kept for sorting, then dropped),
/// in their numbered order.
fn toc_chapters(html: &str, page_url: &str) -> Vec<ChapterOut> {
    if html.trim().is_empty() {
        return Vec::new();
    }
    let page = Html::parse_document(html);
    let base = url::Url::parse(page_url).ok();
    let row = Selector::parse(".toc_w").unwrap();
    let link = Selector::parse("a.toc_a").unwrap();
    let mut found: Vec<(u32, ChapterOut)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for el in page.select(&row) {
        let Some(a) = el.select(&link).next() else { continue };
        let Some(href) = a.attr("href").map(str::trim).filter(|h| !h.is_empty()) else { continue };
        let url = base.as_ref().and_then(|b| b.join(href).ok()).map(|u| u.to_string()).unwrap_or_else(|| href.to_string());
        if !seen.insert(url.clone()) {
            continue;
        }
        let order = el.attr("order").and_then(|o| o.trim().parse().ok()).unwrap_or(0);
        let title = a.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        found.push((
            order,
            ChapterOut { url, title: if title.is_empty() { "Chapter".to_string() } else { title }, volume: None, locked: false },
        ));
    }
    found.sort_by_key(|(order, _)| *order);
    found.into_iter().map(|(_, c)| c).collect()
}

/// A chapter's text through `fetch`.
pub fn chapter_text<F: Fetch>(f: &F, url: &str) -> Result<String, String> {
    let html = f.text(url)?;
    parse_chapter_text(&html)
}

/// A chapter's text: the chp_raw block's HTML.
pub fn parse_chapter_text(html: &str) -> Result<String, String> {
    let page = Html::parse_document(html);
    let content = Selector::parse("div.chp_raw").unwrap();
    let image = Selector::parse("img").unwrap();
    for el in page.select(&content) {
        if !el.text().collect::<String>().trim().is_empty() || el.select(&image).next().is_some() {
            return Ok(el.inner_html());
        }
    }
    Err("No chapter text on the page".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<html lang="en"><body>
      <div class="fic_title">Test Novel</div>
      <div class="fic_image"><img src="https://example.com/cover.jpg"></div>
      <div class="auth_name_fic">Jane Doe</div>
      <span class="fic_genre">Fantasy</span><span class="fic_genre">Action</span>
      <div class="wi_fic_desc"><p>A test story.</p></div>
      <input id="mypostid" value="42">
      <div class="toc_w" order="2"><a class="toc_a" href="https://www.scribblehub.com/read/42-test-novel/chapter/200/">Chapter 2</a></div>
      </body></html>"#;

    const TOC: &str = r#"
      <div class="toc_w" order="2"><a class="toc_a" href="https://www.scribblehub.com/read/42-test-novel/chapter/200/">Chapter 2</a></div>
      <div class="toc_w" order="1"><a class="toc_a" href="https://www.scribblehub.com/read/42-test-novel/chapter/100/">Chapter 1</a></div>"#;

    #[test]
    fn book_from_its_page_and_toc() {
        let book = parse_book_parts("42", "https://www.scribblehub.com/series/42/test-novel", PAGE, TOC).unwrap();
        assert_eq!(book.id, "42");
        assert_eq!(book.title, "Test Novel");
        assert_eq!(book.author.as_deref(), Some("Jane Doe"));
        assert_eq!(book.tags, ["Fantasy", "Action"]);
        assert_eq!(book.chapters.len(), 2);
        assert!(book.chapters[0].url.ends_with("/chapter/100/"));
        assert!(book.chapters[1].url.ends_with("/chapter/200/"));
    }

    #[test]
    fn chapter_text_from_chp_raw() {
        let html = r#"<div class="chp_raw"><p>Once upon a time.</p></div>"#;
        assert!(parse_chapter_text(html).unwrap().contains("Once upon a time."));
    }

    #[test]
    fn book_links() {
        assert!(is_book_url("https://www.scribblehub.com/series/42/test-novel/"));
        assert!(is_book_url("https://www.scribblehub.com/read/42-test-novel/chapter/100/"));
        assert!(!is_book_url("https://www.scribblehub.com/series-finder/?sf=1"));
    }
}
