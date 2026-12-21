//! Madara, the WordPress theme many translation sites run (LNReader's
//! multisrc "madara" template covers some seventy hosts with one
//! plugin). Pure parsing plus a synchronous fetch trait: the app drives
//! it directly, and the WASM build (`plugins/madara`) drives it through
//! Eddy's host fetch imports, so a site redesign is fixed by publishing
//! a new plugin build, not a new app.
//!
//! A book's page carries its details; its chapter list comes from an
//! ajax endpoint: the newer `<book>/ajax/chapters/` POST (paginated),
//! or the classic `admin-ajax.php?action=manga_get_chapters` with the
//! page's novel id. A chapter's text is in the first of a few content
//! blocks that hold anything (`.text-left` and friends). Premium
//! chapters (an element classed `premium-block`) are locked.

use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};

/// Fetches pages for the parser (Eddy's polite, bot-check-aware fetch
/// on the host side; in the WASM build these are host imports).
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

/// Hosts running Madara that Eddy knows (LNReader's multisrc list,
/// without www; a host not listed isn't recognised as a book link).
pub static HOSTS: &[&str] = &[
    "1stkissnovel.org",
    "animeshoy12.com",
    "anslid.com",
    "ar-no.com",
    "araznovel.com",
    "azoramoon.com",
    "bellerepository.com",
    "cenele.com",
    "citrusaurora.com",
    "coralboutique.xyz",
    "daonovel.co",
    "darkstartranslations.com",
    "dragontea.ink",
    "duskblossoms.com",
    "e-kitaplar.com",
    "eternalune.com",
    "etudetranslations.com",
    "fanstranslations.com",
    "fortuneeternal.com",
    "foxaholic.com",
    "guavaread.com",
    "hiraethtranslation.com",
    "hizomanga.net",
    "kakikata.com.tr",
    "lightnovelheaven.com",
    "lightnovelupdates.com",
    "lovelyblossoms.com",
    "lullobox.com",
    "lunarletters.com",
    "massnovel.fr",
    "meownovel.com",
    "mostnovel.com",
    "mtl-novel.com",
    "mysticalmerries.com",
    "nabiscans.com",
    "neosekaitranslations.com",
    "nitromanga.com",
    "noicetranslations.com",
    "novel-lucky.com",
    "novel-short.com",
    "novel4up.com",
    "novelbook.id",
    "novelmultiverse.com",
    "novelnice.com",
    "novelninja.xyz",
    "noveloku.com.tr",
    "novelpdf.xyz",
    "noveltranslate.com",
    "olaoe.cyou",
    "panchotranslations.com",
    "pasteltales.com",
    "ragnarscans.com",
    "ranovel.com",
    "readfanfic.com",
    "salmonlatte.com",
    "sleepytranslations.com",
    "sonicmtl.com",
    "srankmanga.com",
    "sweetescapetranslations.com",
    "tangerinearchive.com",
    "traduccionesamistosas.topmanhuas.org",
    "translatinotaku.net",
    "turkcelightnovels.com",
    "vanovel.com",
    "violetlilytranslation.com",
    "wbnovel.com",
    "webnoveloku.com",
    "webnovelover.com",
    "wooksteahouse.com",
    "wordexcerpt.com",
    "zetrotranslation.com",
];

/// Words that lead a book's address on these sites.
const PREFIXES: [&str; 5] = ["novel", "manga", "series", "book", "title"];

/// First segments that are never a book.
const NOT_BOOK: [&str; 10] = ["page", "search", "category", "genre", "author", "tag", "tags", "home", "wp-admin", "wp-content"];

/// Where a chapter's text can be (the first holding text or a picture).
const CONTENT: [&str; 8] = [
    ".text-left",
    ".text-right",
    ".text-content",
    ".text-chapter-content",
    "novel-chapter",
    ".reading-content",
    ".entry-content",
    ".c-blog-post > div > div:nth-child(2)",
];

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

/// Whether `url` is a book (or chapter) link on a known Madara host.
pub fn is_book_url(url: &str) -> bool {
    book_ref(url).is_some()
}

/// Reads a book through `fetch`: its page, then its chapter list.
pub fn book<F: Fetch>(f: &F, url: &str) -> Result<BookOut, String> {
    let (host, prefix, slug) = book_ref(url).ok_or("Not a Madara book link")?;
    let page_url = match &prefix {
        Some(prefix) => format!("https://{host}/{prefix}/{slug}"),
        None => format!("https://{host}/{slug}"),
    };
    let html = f.text(&page_url)?;
    let chapters_html = chapter_list_html(f, &page_url, &html);
    parse_book_parts(&host, &slug, &page_url, &html, &chapters_html)
}

/// A book's chapter list HTML from its ajax endpoint (the newer
/// `<book>/ajax/chapters/`, else the classic admin-ajax with the page's
/// novel id); "" when neither answers (the page's own list may still
/// have them).
fn chapter_list_html<F: Fetch>(f: &F, page_url: &str, html: &str) -> String {
    let endpoint = format!("{}/ajax/chapters/", page_url.trim_end_matches('/'));
    let first = f
        .post(&endpoint, "application/x-www-form-urlencoded", &[], Some(page_url))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    // Only the endpoint's answer if it holds chapters (a classic site
    // answers it with an error page instead): else the classic below.
    if !first.is_empty() && first.trim() != "0" && !chapter_list(&first, page_url).is_empty() {
        // Paginated: `.pagination a[data-page]` hrefs carry `?page=N`.
        let last_page = {
            let page = Html::parse_document(&first);
            let links = Selector::parse(".pagination a[data-page]").unwrap();
            page.select(&links)
                .filter_map(|a| {
                    let number: u32 = a.attr("data-page")?.trim().parse().ok()?;
                    Some((number, a.attr("href")?.to_string()))
                })
                .max_by_key(|(number, _)| *number)
        };
        let mut all = first;
        if let Some((max, href)) = last_page
            && max > 1
            && let Some(query) = href.split_once('?').map(|(_, query)| query)
            && let Some(template) = query.strip_suffix(|c: char| c.is_ascii_digit())
        {
            for number in 2..=max {
                let url = format!("{endpoint}?{template}{number}");
                if let Ok(bytes) = f.post(&url, "application/x-www-form-urlencoded", &[], Some(page_url)) {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    if !text.is_empty() && text.trim() != "0" {
                        all.push_str(&text);
                    }
                }
            }
        }
        return all;
    }
    let novel_id = {
        let page = Html::parse_document(html);
        let holder = Selector::parse(".rating-post-id, #manga-chapters-holder").unwrap();
        page.select(&holder)
            .next()
            .and_then(|el| el.attr("value").or_else(|| el.attr("data-id")))
            .unwrap_or_default()
            .to_string()
    };
    if novel_id.is_empty() {
        return String::new();
    }
    let origin = url::Url::parse(page_url).ok().map(|u| format!("{}://{}", u.scheme(), u.host_str().unwrap_or_default())).unwrap_or_default();
    let body = format!("action=manga_get_chapters&manga={novel_id}").into_bytes();
    f.post(&format!("{origin}/wp-admin/admin-ajax.php"), "application/x-www-form-urlencoded", &body, Some(page_url))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// The book from its page and its chapter-list HTML.
pub fn parse_book_parts(host: &str, slug: &str, page_url: &str, html: &str, chapters_html: &str) -> Result<BookOut, String> {
    let page = Html::parse_document(html);
    let first = |css: &str| Selector::parse(css).ok().and_then(|sel| page.select(&sel).next());
    let text_of = |css: &str| first(css).map(|e| e.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty());
    let meta = |property: &str| {
        let selector = Selector::parse(&format!("meta[property=\"{property}\"], meta[name=\"{property}\"]")).ok()?;
        page.select(&selector).next().and_then(|m| m.attr("content")).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    };
    let title = [".post-title h1", "#manga-title h1", ".manga-title", "h1"]
        .iter()
        .find_map(|css| text_of(css))
        .or_else(|| meta("og:title"))
        .ok_or("No book on this page")?;

    // Details in `.post-content_item` blocks: an h5 label, its content.
    let (mut author, mut tags) = (None::<String>, Vec::<String>::new());
    if let Ok(items) = Selector::parse(".post-content_item, .post-content") {
        let label_sel = Selector::parse("h5").unwrap();
        let detail_sel = Selector::parse(".summary-content, .summary_content").unwrap();
        let link_sel = Selector::parse("a").unwrap();
        for item in page.select(&items) {
            let label = item.select(&label_sel).next().map(|e| e.text().collect::<String>().trim().to_lowercase()).unwrap_or_default();
            let Some(detail) = item.select(&detail_sel).next() else { continue };
            if label.contains("author") || (label.contains("translator") && author.is_none()) {
                let text = detail.text().collect::<String>();
                let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                if author.is_none() && !text.is_empty() {
                    author = Some(text);
                }
            } else if label.contains("genre") || label.contains("tag") || label.contains("kategori") {
                tags = detail.select(&link_sel).map(|a| a.text().collect::<String>().trim().to_string()).filter(|t| !t.is_empty()).collect();
                if tags.is_empty() {
                    tags = detail.text().collect::<String>().split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
                }
            }
        }
    }

    let description = [".summary__content", ".manga-summary", ".manga-excerpt", ".nhv-novel-synopsis"]
        .iter()
        .find_map(|css| first(css))
        .map(|el| el.inner_html());
    let base = url::Url::parse(page_url).ok();
    let cover_src = |css: &str| {
        let img = first(css)?;
        let src = img.attr("data-src").filter(|s| !s.trim().is_empty()).or_else(|| img.attr("src"))?;
        base.as_ref()?.join(src.trim()).ok().map(|u| u.to_string())
    };
    let covers = cover_src(".summary_image > a > img")
        .or_else(|| cover_src(".nhv-novel-cover img"))
        .or_else(|| meta("og:image"))
        .into_iter()
        .collect();
    let language = first("html").and_then(|h| h.attr("lang")).map(str::to_string);

    let mut chapters = chapter_list(chapters_html, page_url);
    if chapters.is_empty() {
        chapters = chapter_list(html, page_url);
    }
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

/// The chapters in a list's HTML, oldest first (the lists come newest
/// first; volumes' chapters are reversed within their volume), each
/// once. Premium chapters are locked.
pub fn chapter_list(html: &str, page_url: &str) -> Vec<ChapterOut> {
    if html.trim().is_empty() {
        return Vec::new();
    }
    let page = Html::parse_document(html);
    let base = url::Url::parse(page_url).ok();
    let item = Selector::parse(".wp-manga-chapter").unwrap();
    let link = Selector::parse("a").unwrap();
    let parse_one = |el: scraper::ElementRef| -> Option<ChapterOut> {
        let a = el.select(&link).next()?;
        let href = a.attr("href")?.trim();
        if href.is_empty() || href == "#" {
            return None;
        }
        let url = base.as_ref().and_then(|b| b.join(href).ok()).map(|u| u.to_string()).unwrap_or_else(|| href.to_string());
        let title = a.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        let locked = el.value().attr("class").is_some_and(|class| class.split_whitespace().any(|c| c == "premium-block"));
        Some(ChapterOut { url, title: if title.is_empty() { "Chapter".to_string() } else { title }, volume: None, locked })
    };

    let mut chapters: Vec<ChapterOut> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_reversed = |mut list: Vec<ChapterOut>| {
        list.reverse();
        for chapter in list {
            if seen.insert(chapter.url.clone()) {
                chapters.push(chapter);
            }
        }
    };
    let volumes = Selector::parse("li.parent.has-child").unwrap();
    let mut in_volume = std::collections::HashSet::new();
    for volume in page.select(&volumes) {
        let mut mine = Vec::new();
        for el in volume.select(&item) {
            if let Some(chapter) = parse_one(el) {
                in_volume.insert(chapter.url.clone());
                mine.push(chapter);
            }
        }
        push_reversed(mine);
    }
    let outside: Vec<ChapterOut> = page
        .select(&item)
        .filter_map(parse_one)
        .filter(|c| !in_volume.contains(&c.url))
        .collect();
    if !outside.is_empty() {
        push_reversed(outside);
    }
    chapters
}

/// A chapter's text through `fetch`.
pub fn chapter_text<F: Fetch>(f: &F, url: &str) -> Result<String, String> {
    let html = f.text(url)?;
    parse_chapter_text(&html)
}

/// A chapter's text: the first content block holding text or a picture.
pub fn parse_chapter_text(html: &str) -> Result<String, String> {
    let page = Html::parse_document(html);
    let image = Selector::parse("img").unwrap();
    for css in CONTENT {
        let Ok(sel) = Selector::parse(css) else { continue };
        if let Some(el) = page.select(&sel).next()
            && (!el.text().collect::<String>().trim().is_empty() || el.select(&image).next().is_some())
        {
            return Ok(el.inner_html());
        }
    }
    Err("No chapter text on the page".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<html lang="en"><body>
      <div class="post-title"><h1>Test Novel</h1></div>
      <div class="summary_image"><a><img data-src="https://example.com/cover.jpg"></a></div>
      <div class="post-content_item"><h5>Author(s)</h5><div class="summary-content"><a>Jane Doe</a></div></div>
      <div class="post-content_item"><h5>Genre(s)</h5><div class="summary-content"><a>Fantasy</a> <a>Action</a></div></div>
      <div class="summary__content"><p>A test story.</p></div>
      </body></html>"#;

    // As Madara lists them: newest first.
    const CHAPTERS: &str = r#"
      <li class="wp-manga-chapter premium-block"><a href="https://example.com/novel/test-novel/chapter-3/">Chapter 3</a></li>
      <li class="wp-manga-chapter"><a href="https://example.com/novel/test-novel/chapter-2/">Chapter 2</a><span class="chapter-release-date">Jan 2</span></li>
      <li class="wp-manga-chapter"><a href="https://example.com/novel/test-novel/chapter-1/">Chapter 1</a></li>"#;

    struct Fixture;
    impl Fetch for Fixture {
        fn text(&self, url: &str) -> Result<String, String> {
            if url.contains("test-novel") { Ok(PAGE.to_string()) } else { Err("no page".to_string()) }
        }
        fn post(&self, _url: &str, _ct: &str, _body: &[u8], _referer: Option<&str>) -> Result<Vec<u8>, String> {
            Ok(CHAPTERS.as_bytes().to_vec())
        }
    }

    #[test]
    fn book_from_its_page_and_list() {
        let url = "https://lightnovelheaven.com/novel/test-novel";
        let book = parse_book_parts("lightnovelheaven.com", "test-novel", url, PAGE, CHAPTERS).unwrap();
        assert_eq!(book.id, "lightnovelheaven.com/test-novel");
        assert_eq!(book.title, "Test Novel");
        assert_eq!(book.author.as_deref(), Some("Jane Doe"));
        assert_eq!(book.tags, ["Fantasy", "Action"]);
        assert_eq!(book.covers, ["https://example.com/cover.jpg"]);
        assert_eq!(book.chapters.len(), 3);
        // Oldest first, the premium one locked.
        assert!(book.chapters[0].url.ends_with("chapter-1/"));
        assert!(book.chapters[1].url.ends_with("chapter-2/"));
        assert!(book.chapters[2].url.ends_with("chapter-3/") && book.chapters[2].locked);
    }

    #[test]
    fn book_through_fetch() {
        // The fixture fetcher answers the book page by its slug URL and
        // the chapter endpoint with the list.
        let book_out = {
            let f = Fixture;
            let page_url = "https://lightnovelheaven.com/novel/test-novel";
            let html = f.text(page_url).unwrap();
            let list = chapter_list_html(&f, page_url, &html);
            parse_book_parts("lightnovelheaven.com", "test-novel", page_url, &html, &list).unwrap()
        };
        assert_eq!(book_out.chapters.len(), 3);
    }

    #[test]
    fn chapter_text_from_its_content_block() {
        let html = r#"<div class="reading-content"><div class="text-left"><p>Once upon a time.</p></div></div>"#;
        let body = parse_chapter_text(html).unwrap();
        assert!(body.contains("Once upon a time."));
    }

    #[test]
    fn book_links() {
        assert!(is_book_url("https://lightnovelheaven.com/novel/some-book/"));
        assert!(is_book_url("https://www.noveltranslate.com/some-book/chapter-12/"));
        assert!(!is_book_url("https://lightnovelheaven.com/category/romance/"));
        assert!(!is_book_url("https://www.royalroad.com/fiction/123/some-book"));
    }
}
