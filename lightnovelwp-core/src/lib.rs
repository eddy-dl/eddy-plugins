//! LightNovelWP (the Themesia WordPress novel theme many translation
//! sites run; LNReader's multisrc "lightnovelwp" template): a book's
//! page carries everything — cover and title on the `ts-post-image`
//! element, genres, author in the `spe`/`serl` info blocks, and its
//! chapter list in the `eplister` (`.epl-num` number, `.epl-title`,
//! `.epl-price` marking paid chapters). A chapter's text is the
//! `epcontent` block. Pure parsing plus a synchronous fetch trait, so
//! the same code runs natively and as Eddy's WASM plugin.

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

/// Hosts running LightNovelWP that Eddy knows (LNReader's multisrc
/// list, without www, minus the ones marked down; a host not listed
/// isn't recognised as a book link).
pub static HOSTS: &[&str] = &[
    "arcanetranslations.com",
    "bacalightnovel.co",
    "blume-verse.com",
    "centralnovel.com",
    "daotranslate.com",
    "dobynovels.com",
    "free.kolnovel.com",
    "hyacinthbloom.com",
    "ippotranslations.com",
    "knoxt.space",
    "kodekslibrary.com",
    "kolnovel.com",
    "lazygirltranslations.com",
    "lightnovelfr.com",
    "namevt.com",
    "noblemtl.com",
    "novelsknight.punchmanga.online",
    "novelsparadise.site",
    "noveltr.com",
    "ossantl.my.id",
    "primodialtranslation.com",
    "requiemtls.com",
    "sektenovel.web.id",
    "systemtranslation.com",
    "teamchmantranslations.com",
    "transweaver.com",
    "universalnovel.com",
    "vandytranslate.com",
    "whitemoonlightnovels.com",
];

/// Words that lead a book's address on these sites.
const PREFIXES: [&str; 6] = ["series", "novel", "manga", "book", "title", "seri"];

/// First segments that are never a book.
const NOT_BOOK: [&str; 10] = ["page", "search", "category", "genre", "author", "tag", "tags", "home", "wp-admin", "wp-content"];

/// A book link's (host, prefix, slug): `<host>/<prefix>/<slug>/…`, or a
/// bare `<host>/<slug>/…` (a chapter's included in both shapes).
pub fn book_ref(url: &str) -> Option<(String, Option<String>, String)> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.trim_start_matches("www.").to_lowercase();
    if !HOSTS.contains(&host.as_str()) {
        return None;
    }
    let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    let first = segments.first().copied()?;
    if PREFIXES.contains(&first) {
        Some((host, Some(first.to_string()), segments.get(1)?.to_string()))
    } else if NOT_BOOK.contains(&first) {
        None
    } else if segments.len() == 1 || segments[1].starts_with("chapter") {
        Some((host, None, first.to_string()))
    } else {
        None
    }
}

/// Whether `url` is a book (or chapter) link on a known LightNovelWP host.
pub fn is_book_url(url: &str) -> bool {
    book_ref(url).is_some()
}

/// Reads a book through `fetch` (its page carries the chapter list).
pub fn book<F: Fetch>(f: &F, url: &str) -> Result<BookOut, String> {
    let (host, prefix, slug) = book_ref(url).ok_or("Not a LightNovelWP book link")?;
    let page_url = match &prefix {
        Some(prefix) => format!("https://{host}/{prefix}/{slug}"),
        None => format!("https://{host}/{slug}"),
    };
    let html = f.text(&page_url)?;
    parse_book_parts(&host, &slug, &page_url, &html)
}

/// The trailing number in a chapter's label ("Chapter 12" -> 12).
fn trailing_number(text: &str) -> Option<u32> {
    let digits: String = text.trim_end().chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect();
    digits.parse().ok()
}

/// The book from its page.
pub fn parse_book_parts(host: &str, slug: &str, page_url: &str, html: &str) -> Result<BookOut, String> {
    let page = Html::parse_document(html);
    let first = |css: &str| Selector::parse(css).ok().and_then(|sel| page.select(&sel).next());
    let text_of = |css: &str| first(css).map(|e| e.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty());
    let meta = |property: &str| {
        let selector = Selector::parse(&format!("meta[property=\"{property}\"], meta[name=\"{property}\"]")).ok()?;
        page.select(&selector).next().and_then(|m| m.attr("content")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    };
    let base = url::Url::parse(page_url).ok();
    let origin = base.as_ref().map(|u| format!("{}://{}", u.scheme(), u.host_str().unwrap_or_default())).unwrap_or_default();

    // Cover (and often the name) ride on the ts-post-image element.
    let themed = first(".ts-post-image");
    let title = themed
        .and_then(|el| el.attr("title").map(|t| t.trim().to_string()).filter(|t| !t.is_empty()))
        .or_else(|| text_of("h1"))
        .or_else(|| meta("og:title"))
        .ok_or("No book on this page")?;
    let covers = themed
        .and_then(|el| {
            let src = el.attr("data-src").filter(|s| !s.trim().is_empty()).or_else(|| el.attr("src"))?;
            base.as_ref()?.join(src.trim()).ok().map(|u| u.to_string())
        })
        .or_else(|| meta("og:image"))
        .into_iter()
        .collect();

    let tags = Selector::parse(".genxed a, .sertogenre a")
        .map(|sel| {
            page.select(&sel)
                .map(|a| a.text().collect::<String>().trim().to_string())
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    // Author: a `.spe`/`.serl` block whose first span labels it author
    // (in whatever language the site runs), the value after it.
    let mut author = None;
    if let Ok(blocks) = Selector::parse(".spe, .serl") {
        let span = Selector::parse("span").unwrap();
        for block in page.select(&blocks) {
            let mut spans = block.select(&span);
            let Some(label_el) = spans.next() else { continue };
            let label_raw = label_el.text().collect::<String>();
            let label = label_raw.trim().trim_end_matches(':').trim().to_lowercase();
            let is_author = label.contains("author") || ["auteur", "autor", "yazar", "الكاتب"].contains(&label.as_str());
            if !is_author {
                continue;
            }
            let value = spans
                .next()
                .map(|el| el.text().collect::<String>().trim().to_string())
                .filter(|t| !t.is_empty())
                .or_else(|| {
                    let full = block.text().collect::<String>();
                    let rest = full.replacen(&label_raw, "", 1);
                    let rest = rest.trim().trim_start_matches(':').trim().to_string();
                    (!rest.is_empty()).then_some(rest)
                });
            if let Some(value) = value {
                author = Some(value);
                break;
            }
        }
    }

    let description = first("div.entry-content")
        .or_else(|| first("[itemprop='description']"))
        .map(|el| el.inner_html());
    let language = first("html").and_then(|h| h.attr("lang")).map(str::to_string);

    // Chapters in the eplister, as listed.
    let mut chapters: Vec<(Option<u32>, ChapterOut)> = Vec::new();
    if let Ok(list_sel) = Selector::parse(".eplister") {
        let li_sel = Selector::parse("li").unwrap();
        let a_sel = Selector::parse("a").unwrap();
        for list in page.select(&list_sel) {
            for li in list.select(&li_sel) {
                let Some(a) = li.select(&a_sel).next() else { continue };
                let Some(href) = a.attr("href").map(str::trim).filter(|h| !h.is_empty() && *h != "#") else { continue };
                // Chapters may link the main host from a subdomain:
                // keep the path, on this book's host.
                let url = base
                    .as_ref()
                    .and_then(|b| b.join(href).ok())
                    .map(|u| match u.query() {
                        Some(query) => format!("{origin}{}{query}", u.path()),
                        None => format!("{origin}{}", u.path()),
                    })
                    .unwrap_or_else(|| href.to_string());
                let text_of_sel = |css: &str| {
                    Selector::parse(css).ok().and_then(|sel| li.select(&sel).next()).map(|e| e.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty())
                };
                let num_text = text_of_sel(".epl-num");
                let mut chapter_title = text_of_sel(".epl-title").unwrap_or_else(|| a.text().collect::<String>().trim().to_string());
                if let Some(rest) = chapter_title.strip_prefix(title.as_str()) {
                    chapter_title = rest.trim().to_string();
                }
                let price = text_of_sel(".epl-price").unwrap_or_default().to_lowercase();
                let locked = num_text.as_deref().is_some_and(|t| t.contains('🔒'))
                    || !["", "free", "gratuit", "libre", "livre", "مجاني"].contains(&price.trim());
                let number = num_text.as_deref().and_then(trailing_number).or_else(|| trailing_number(&chapter_title));
                chapters.push((
                    number,
                    ChapterOut {
                        url,
                        title: if chapter_title.is_empty() { "Chapter".to_string() } else { chapter_title },
                        volume: None,
                        locked,
                    },
                ));
            }
        }
    }
    // Newest first on most installs: read oldest first either way.
    if chapters.len() > 1
        && let (Some(first), Some(last)) = (chapters.first().and_then(|(n, _)| *n), chapters.last().and_then(|(n, _)| *n))
        && first > last
    {
        chapters.reverse();
    }
    let mut seen = std::collections::HashSet::new();
    let chapters: Vec<ChapterOut> = chapters.into_iter().map(|(_, c)| c).filter(|c| seen.insert(c.url.clone())).collect();
    if chapters.is_empty() {
        return Err("This book has no chapters (or the page changed)".to_string());
    }

    Ok(BookOut {
        id: format!("{host}/{slug}"),
        url: meta("og:url").unwrap_or_else(|| page_url.to_string()),
        title,
        author,
        tags,
        description,
        covers,
        language,
        chapters,
    })
}

/// A chapter's text through `fetch`.
pub fn chapter_text<F: Fetch>(f: &F, url: &str) -> Result<String, String> {
    let html = f.text(url)?;
    parse_chapter_text(&html)
}

/// A chapter's text: the epcontent block's HTML.
pub fn parse_chapter_text(html: &str) -> Result<String, String> {
    let page = Html::parse_document(html);
    let content = Selector::parse(".epcontent").unwrap();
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
      <div class="ts-post-image" title="Test Novel" data-src="https://example.com/cover.jpg"></div>
      <div class="genxed"><a>Fantasy</a><a>Action</a></div>
      <div class="serl"><span>Author</span><span>Jane Doe</span></div>
      <div class="entry-content"><p>A test story.</p></div>
      <ul class="eplister">
        <li><a href="https://example.com/series/test-novel/chapter-2/">x</a><span class="epl-num">2</span><span class="epl-title">Test Novel Chapter 2</span><span class="epl-price">Free</span></li>
        <li><a href="/series/test-novel/chapter-1/">x</a><span class="epl-num">1</span><span class="epl-title">Chapter 1</span><span class="epl-price"></span></li>
        <li><a href="/series/test-novel/chapter-3/">x</a><span class="epl-num">🔒 3</span><span class="epl-title">Chapter 3</span><span class="epl-price">10 Coins</span></li>
      </ul>
      </body></html>"#;

    #[test]
    fn book_from_its_page() {
        let book = parse_book_parts("example.com", "test-novel", "https://example.com/series/test-novel", PAGE).unwrap();
        assert_eq!(book.title, "Test Novel");
        assert_eq!(book.author.as_deref(), Some("Jane Doe"));
        assert_eq!(book.tags, ["Fantasy", "Action"]);
        assert_eq!(book.covers, ["https://example.com/cover.jpg"]);
        assert_eq!(book.chapters.len(), 3);
        // Document order here is 2,1,3 (not monotonic): kept as listed.
        assert!(book.chapters[0].url.ends_with("chapter-2/"));
        assert!(book.chapters[2].locked);
    }

    #[test]
    fn chapters_read_oldest_first() {
        // Listed newest first, as most installs do.
        let page = r#"<div class="ts-post-image" title="Test Novel"></div>
          <ul class="eplister">
            <li><a href="/series/test-novel/chapter-3/">x</a><span class="epl-num">3</span><span class="epl-title">Chapter 3</span><span class="epl-price">Free</span></li>
            <li><a href="/series/test-novel/chapter-2/">x</a><span class="epl-num">2</span><span class="epl-title">Chapter 2</span><span class="epl-price">Free</span></li>
            <li><a href="/series/test-novel/chapter-1/">x</a><span class="epl-num">1</span><span class="epl-title">Chapter 1</span><span class="epl-price">Free</span></li>
          </ul>"#;
        let book = parse_book_parts("example.com", "test-novel", "https://example.com/series/test-novel", page).unwrap();
        assert!(book.chapters[0].url.ends_with("chapter-1/"), "oldest first: {:?}", book.chapters.iter().map(|c| &c.url).collect::<Vec<_>>());
        assert!(book.chapters[2].url.ends_with("chapter-3/"));
    }

    #[test]
    fn chapter_text_from_epcontent() {
        let html = r#"<div class="epcontent"><p>Once upon a time.</p></div>"#;
        assert!(parse_chapter_text(html).unwrap().contains("Once upon a time."));
    }

    #[test]
    fn book_links() {
        assert!(is_book_url("https://kolnovel.com/series/some-book/"));
        assert!(is_book_url("https://www.noblemtl.com/some-book/chapter-12/"));
        assert!(!is_book_url("https://kolnovel.com/category/romance/"));
        assert!(!is_book_url("https://www.royalroad.com/fiction/123/some-book"));
    }
}
