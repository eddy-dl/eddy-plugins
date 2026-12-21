//! Eddy's LightNovelWP extractor as a WASM plugin: the host (Eddy) fetches
//! through its imports below — polite, bot-check-aware, exactly as its
//! own extractors fetch — and this crate only parses. A site redesign
//! is fixed by publishing a new build of this crate (and a new entry in
//! the plugin index), not a new app build.
//!
//! Boundary: strings in and out are (ptr, len) in guest memory, packed
//! into one u64 (ptr low, len high); ptr 0 is an error. JSON in/out.

use serde::Deserialize;

unsafe extern "C" {
    fn eddy_fetch_text(url_ptr: *const u8, url_len: usize) -> u64;
    fn eddy_fetch_post(
        url_ptr: *const u8,
        url_len: usize,
        content_type_ptr: *const u8,
        content_type_len: usize,
        body_ptr: *const u8,
        body_len: usize,
        referer_ptr: *const u8,
        referer_len: usize,
    ) -> u64;
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(size: u32) -> u32 {
    let mut buf = Vec::<u8>::with_capacity(size as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn dealloc(ptr: u32, size: u32) {
    if ptr != 0 && size > 0 {
        drop(unsafe { Vec::from_raw_parts(ptr as *mut u8, size as usize, size as usize) });
    }
}

fn pack(bytes: &[u8]) -> u64 {
    let ptr = alloc(bytes.len() as u32);
    if !bytes.is_empty() {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len()) };
    }
    ((bytes.len() as u64) << 32) | ptr as u64
}

fn unpack(packed: u64) -> Option<Vec<u8>> {
    let ptr = packed as u32;
    let len = (packed >> 32) as u32;
    if ptr == 0 {
        return None;
    }
    let bytes = if len == 0 { Vec::new() } else { unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) }.to_vec() };
    dealloc(ptr, len);
    Some(bytes)
}

fn read_input<'a>(ptr: u32, len: u32) -> &'a [u8] {
    if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) } }
}

struct Fetcher;

fn borrowed(bytes: &[u8]) -> (*const u8, usize) {
    (bytes.as_ptr(), bytes.len())
}

impl eddy_novel_cores::lightnovelwp::Fetch for Fetcher {
    fn text(&self, url: &str) -> Result<String, String> {
        let (ptr, len) = borrowed(url.as_bytes());
        let bytes = unpack(unsafe { eddy_fetch_text(ptr, len) }).ok_or_else(|| format!("couldn't fetch {url}"))?;
        String::from_utf8(bytes).map_err(|e| e.to_string())
    }

    fn post(&self, url: &str, content_type: &str, body: &[u8], referer: Option<&str>) -> Result<Vec<u8>, String> {
        let (url_ptr, url_len) = borrowed(url.as_bytes());
        let (ct_ptr, ct_len) = borrowed(content_type.as_bytes());
        let (body_ptr, body_len) = borrowed(body);
        let (ref_ptr, ref_len) = match referer {
            Some(referer) => borrowed(referer.as_bytes()),
            None => (std::ptr::null(), 0),
        };
        unpack(unsafe { eddy_fetch_post(url_ptr, url_len, ct_ptr, ct_len, body_ptr, body_len, ref_ptr, ref_len) })
            .ok_or_else(|| format!("couldn't post to {url}"))
    }
}

fn reply(result: Result<serde_json::Value, String>) -> u64 {
    let value = match result {
        Ok(value) => value,
        Err(error) => serde_json::json!({ "error": error }),
    };
    pack(value.to_string().as_bytes())
}

#[derive(Deserialize)]
struct BookInput {
    url: String,
}

#[derive(Deserialize)]
struct ChapterInput {
    html: String,
}

#[unsafe(no_mangle)]
pub extern "C" fn plugin_info() -> u64 {
    pack(br#"{"id":"lightnovelwp","name":"LightNovelWP","version":1}"#)
}

#[unsafe(no_mangle)]
pub extern "C" fn parse_book(ptr: u32, len: u32) -> u64 {
    let input: BookInput = match serde_json::from_slice(read_input(ptr, len)) {
        Ok(input) => input,
        Err(e) => return reply(Err(format!("bad book request: {e}"))),
    };
    match eddy_novel_cores::lightnovelwp::book(&Fetcher, &input.url) {
        Ok(book) => reply(serde_json::to_value(book).map_err(|e| e.to_string())),
        Err(e) => reply(Err(e)),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn parse_chapter(ptr: u32, len: u32) -> u64 {
    let input: ChapterInput = match serde_json::from_slice(read_input(ptr, len)) {
        Ok(input) => input,
        Err(e) => return reply(Err(format!("bad chapter request: {e}"))),
    };
    match eddy_novel_cores::lightnovelwp::parse_chapter_text(&input.html) {
        Ok(body) => reply(Ok(serde_json::json!({ "body": body }))),
        Err(e) => reply(Err(e)),
    }
}
