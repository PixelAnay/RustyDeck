//! Custom fonts (BLUEPRINT 14.3): upload, list, delete and serve.
//!
//! Files live in `<config>/fonts/<id>.<ext>` with an `index.json` that maps ids to family names. The id is the
//! lowercase slug of the family. Only `ttf`, `otf` and `woff2` are accepted, decided by the first bytes of the file
//! and not by a name or a header the client sends. A font is served with its own content type and `nosniff`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use axum::body::Body;
use axum::http::{header, Response, StatusCode};
use serde::{Deserialize, Serialize};

/// Largest font file. The editor checks the same number first.
pub const MAX_FONT_BYTES: usize = 4 * 1024 * 1024;
/// Most fonts kept at once.
pub const MAX_FONTS: usize = 30;
const MAX_FAMILY: usize = 64;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FontError {
    #[error(
        "the family name must be 1 to 64 letters, digits, spaces, dots, dashes or underscores"
    )]
    BadFamily,
    #[error("the file is empty")]
    Empty,
    #[error("the file is larger than 4 MB")]
    TooLarge,
    #[error("the file is not a TrueType, OpenType or WOFF2 font")]
    BadType,
    #[error("at most 30 fonts can be stored; delete one first")]
    TooMany,
    #[error("no font with that id")]
    NotFound,
    #[error("cannot store the font: {0}")]
    Io(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontEntry {
    pub id: String,
    pub family: String,
    pub bytes: u64,
    /// `ttf`, `otf` or `woff2`.
    pub ext: String,
}

/// The wire form the editor reads: no extension.
#[derive(Debug, Serialize)]
pub struct FontInfo {
    pub id: String,
    pub family: String,
    pub bytes: u64,
}

/// Called after a font is stored or deleted, outside the index lock.
pub type ChangeHook = Box<dyn Fn() + Send + Sync>;

pub struct Fonts {
    dir: PathBuf,
    index: Mutex<Vec<FontEntry>>,
    on_change: std::sync::OnceLock<ChangeHook>,
}

impl std::fmt::Debug for Fonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fonts")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

/// Font type from the first bytes: `wOF2`, `OTTO`, `true` or version 1.0 of TrueType.
pub fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    match bytes.get(..4)? {
        b"wOF2" => Some(("woff2", "font/woff2")),
        b"OTTO" => Some(("otf", "font/otf")),
        [0, 1, 0, 0] | b"true" => Some(("ttf", "font/ttf")),
        _ => None,
    }
}

/// Lowercase letters, digits and dashes of a family name.
pub fn slug(family: &str) -> String {
    let mut out = String::new();
    for c in family.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

fn valid_family(f: &str) -> bool {
    let t = f.trim();
    !t.is_empty()
        && t.chars().count() <= MAX_FAMILY
        && !slug(t).is_empty()
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_'))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_FAMILY
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Fonts {
    /// Open (and create) the font folder. A damaged index starts empty; the files stay.
    pub fn open(dir: &Path) -> Result<Self, FontError> {
        std::fs::create_dir_all(dir).map_err(|e| FontError::Io(e.to_string()))?;
        let index = std::fs::read_to_string(dir.join("index.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<FontEntry>>(&t).ok())
            .unwrap_or_default()
            .into_iter()
            // The index is data on disk: trust nothing in it that becomes part of a path.
            .filter(|e| valid_id(&e.id) && matches!(e.ext.as_str(), "ttf" | "otf" | "woff2"))
            .collect();
        Ok(Self {
            dir: dir.to_path_buf(),
            index: Mutex::new(index),
            on_change: std::sync::OnceLock::new(),
        })
    }

    /// Register the consumer told about every upload and delete (the `appearance` topic). Set once.
    pub fn set_on_change(&self, hook: ChangeHook) {
        let _ = self.on_change.set(hook);
    }

    fn changed(&self) {
        if let Some(h) = self.on_change.get() {
            h();
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<FontEntry>> {
        self.index.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn save(&self, list: &[FontEntry]) -> Result<(), FontError> {
        let text = serde_json::to_string_pretty(list).map_err(|e| FontError::Io(e.to_string()))?;
        let tmp = self.dir.join("index.json.tmp");
        std::fs::write(&tmp, text)
            .and_then(|()| std::fs::rename(&tmp, self.dir.join("index.json")))
            .map_err(|e| FontError::Io(e.to_string()))
    }

    pub fn list(&self) -> Vec<FontInfo> {
        self.lock()
            .iter()
            .map(|e| FontInfo {
                id: e.id.clone(),
                family: e.family.clone(),
                bytes: e.bytes,
            })
            .collect()
    }

    /// Store a font under the family name. The same family replaces the old file.
    pub fn put(&self, family: &str, bytes: &[u8]) -> Result<FontInfo, FontError> {
        let info = self.put_inner(family, bytes)?;
        self.changed();
        Ok(info)
    }

    fn put_inner(&self, family: &str, bytes: &[u8]) -> Result<FontInfo, FontError> {
        let family = family.trim();
        if !valid_family(family) {
            return Err(FontError::BadFamily);
        }
        if bytes.is_empty() {
            return Err(FontError::Empty);
        }
        if bytes.len() > MAX_FONT_BYTES {
            return Err(FontError::TooLarge);
        }
        let (ext, _) = sniff(bytes).ok_or(FontError::BadType)?;
        let id = slug(family);
        let mut list = self.lock();
        let old = list.iter().position(|e| e.id == id);
        if old.is_none() && list.len() >= MAX_FONTS {
            return Err(FontError::TooMany);
        }
        let file = self.dir.join(format!("{id}.{ext}"));
        std::fs::write(&file, bytes).map_err(|e| FontError::Io(e.to_string()))?;
        let entry = FontEntry {
            id: id.clone(),
            family: family.to_owned(),
            bytes: bytes.len() as u64,
            ext: ext.to_owned(),
        };
        if let Some(i) = old {
            let prev = std::mem::replace(&mut list[i], entry);
            if prev.ext != ext {
                let _ = std::fs::remove_file(self.dir.join(format!("{id}.{}", prev.ext)));
            }
        } else {
            list.push(entry);
        }
        self.save(&list)?;
        Ok(FontInfo {
            id,
            family: family.to_owned(),
            bytes: bytes.len() as u64,
        })
    }

    pub fn delete(&self, id: &str) -> Result<(), FontError> {
        self.delete_inner(id)?;
        self.changed();
        Ok(())
    }

    fn delete_inner(&self, id: &str) -> Result<(), FontError> {
        let mut list = self.lock();
        let i = list
            .iter()
            .position(|e| e.id == id)
            .ok_or(FontError::NotFound)?;
        let e = list.remove(i);
        let _ = std::fs::remove_file(self.dir.join(format!("{}.{}", e.id, e.ext)));
        self.save(&list)
    }

    /// `GET /asset/font/<id>`: the file with its content type, 404 for an unknown id.
    pub fn response(&self, id: &str) -> Response<Body> {
        let entry = self.lock().iter().find(|e| e.id == id).cloned();
        let Some(e) = entry else {
            return not_found();
        };
        let Ok(bytes) = std::fs::read(self.dir.join(format!("{}.{}", e.id, e.ext))) else {
            return not_found();
        };
        let mime = sniff(&bytes).map_or("application/octet-stream", |(_, m)| m);
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(bytes))
            .unwrap_or_else(|_| not_found())
    }
}

fn not_found() -> Response<Body> {
    let mut r = Response::new(Body::empty());
    *r.status_mut() = StatusCode::NOT_FOUND;
    r
}

fn fonts(st: &AppState) -> Result<std::sync::Arc<Fonts>, HttpResponse> {
    st.fonts.clone().ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "fonts are not available"})),
        )
            .into_response()
    })
}

fn fail(e: &FontError) -> HttpResponse {
    let status = match e {
        FontError::NotFound => StatusCode::NOT_FOUND,
        FontError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        FontError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    };
    (status, Json(json!({"error": e.to_string()}))).into_response()
}

/// `/api/fonts` routes (local listener, behind the local session).
pub fn local_routes() -> Router<AppState> {
    Router::new()
        .route("/fonts", get(list))
        .route(
            "/fonts/{family}",
            post(upload).layer(DefaultBodyLimit::max(MAX_FONT_BYTES + 1024)),
        )
        .route("/fonts/{id}/delete", post(remove))
}

async fn list(State(st): State<AppState>) -> HttpResponse {
    match fonts(&st) {
        Ok(f) => Json(json!({"fonts": f.list()})).into_response(),
        Err(r) => r,
    }
}

async fn upload(
    State(st): State<AppState>,
    UrlPath(family): UrlPath<String>,
    body: axum::body::Bytes,
) -> HttpResponse {
    let f = match fonts(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    let r = tokio::task::spawn_blocking(move || f.put(&family, &body)).await;
    match r {
        Ok(Ok(info)) => Json(info).into_response(),
        Ok(Err(e)) => fail(&e),
        Err(e) => fail(&FontError::Io(e.to_string())),
    }
}

async fn remove(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> HttpResponse {
    let f = match fonts(&st) {
        Ok(f) => f,
        Err(r) => return r,
    };
    match tokio::task::spawn_blocking(move || f.delete(&id)).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(e)) => fail(&e),
        Err(e) => fail(&FontError::Io(e.to_string())),
    }
}

/// `GET /asset/font/<id>` on the local listener.
pub async fn serve(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> HttpResponse {
    match st.fonts {
        Some(f) => f.response(&id),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

// ---- HTTP -----------------------------------------------------------------------------------------------------

use axum::extract::{DefaultBodyLimit, Path as UrlPath, State};
use axum::response::{IntoResponse, Response as HttpResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

use crate::server::AppState;

#[cfg(test)]
mod tests {
    use super::*;

    fn woff2() -> Vec<u8> {
        let mut v = b"wOF2".to_vec();
        v.extend_from_slice(&[0; 40]);
        v
    }

    #[test]
    fn stores_lists_serves_replaces_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let f = Fonts::open(dir.path()).unwrap();
        let info = f.put("Fira Sans", &woff2()).unwrap();
        assert_eq!(info.id, "fira-sans");
        assert_eq!(f.list().len(), 1);
        let r = f.response("fira-sans");
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "font/woff2");
        assert_eq!(r.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        // Same family again replaces it, also with another type.
        let mut ttf = vec![0, 1, 0, 0];
        ttf.extend_from_slice(&[7; 20]);
        f.put("Fira  Sans", &ttf).unwrap();
        assert_eq!(f.list().len(), 1);
        assert_eq!(f.list()[0].bytes, 24);
        assert_eq!(
            f.response("fira-sans").headers()[header::CONTENT_TYPE],
            "font/ttf"
        );
        assert!(!dir.path().join("fira-sans.woff2").exists());
        // The index survives a restart.
        assert_eq!(Fonts::open(dir.path()).unwrap().list().len(), 1);
        f.delete("fira-sans").unwrap();
        assert!(f.list().is_empty());
        assert_eq!(f.response("fira-sans").status(), StatusCode::NOT_FOUND);
        assert_eq!(f.delete("fira-sans"), Err(FontError::NotFound));
    }

    #[test]
    fn refuses_other_types_names_and_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let f = Fonts::open(dir.path()).unwrap();
        assert_eq!(
            f.put("A", b"<svg onload=alert(1)>").unwrap_err(),
            FontError::BadType
        );
        assert_eq!(
            f.put("A", b"MZ\x90\x00 an exe").unwrap_err(),
            FontError::BadType
        );
        assert_eq!(f.put("A", b"").unwrap_err(), FontError::Empty);
        assert_eq!(f.put("../x", &woff2()).unwrap_err(), FontError::BadFamily);
        assert_eq!(f.put("a/b", &woff2()).unwrap_err(), FontError::BadFamily);
        assert_eq!(f.put("  ", &woff2()).unwrap_err(), FontError::BadFamily);
        assert_eq!(f.put("---", &woff2()).unwrap_err(), FontError::BadFamily);
        assert_eq!(
            f.put(&"x".repeat(65), &woff2()).unwrap_err(),
            FontError::BadFamily
        );
        let mut big = woff2();
        big.resize(MAX_FONT_BYTES + 1, 0);
        assert_eq!(f.put("Big", &big).unwrap_err(), FontError::TooLarge);
        assert!(f.list().is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn caps_the_number_of_fonts_but_still_replaces() {
        let dir = tempfile::tempdir().unwrap();
        let f = Fonts::open(dir.path()).unwrap();
        for i in 0..MAX_FONTS {
            f.put(&format!("Font {i}"), &woff2()).unwrap();
        }
        assert_eq!(f.put("One more", &woff2()).unwrap_err(), FontError::TooMany);
        f.put("Font 3", &woff2()).unwrap();
        assert_eq!(f.list().len(), MAX_FONTS);
    }

    #[test]
    fn a_hostile_index_cannot_reach_other_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("index.json"),
            r#"[{"id":"..\\evil","family":"x","bytes":1,"ext":"ttf"},
                {"id":"ok","family":"Ok","bytes":1,"ext":"exe"},
                {"id":"fine","family":"Fine","bytes":1,"ext":"ttf"}]"#,
        )
        .unwrap();
        let f = Fonts::open(dir.path()).unwrap();
        assert_eq!(f.list().len(), 1);
        assert_eq!(f.response("..\\evil").status(), StatusCode::NOT_FOUND);
    }
}
