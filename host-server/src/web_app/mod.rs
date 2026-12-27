mod page_headers;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, ensure};
use axum::Router;
use axum::extract::{Request, State};
use axum::http::HeaderValue;
use axum::http::header::CACHE_CONTROL;
use axum::middleware::{self, Next};
use axum::response::Response;
use rust_i18n::t;
use tower_http::services::ServeDir;

use self::page_headers::PageHeaders;
use crate::strings::{WEB_APP_HEADERS_INVALID, WEB_APP_INCOMPLETE};

const HEADER_RULES: &str = "_headers";
const FILES_NAMED_BY_CONTENT: &str = "/assets/";
const KEEP_FOR_A_YEAR: HeaderValue =
    HeaderValue::from_static("public, max-age=31536000, immutable");
const ASK_EVERY_TIME: HeaderValue = HeaderValue::from_static("no-cache");

pub struct WebApp {
    folder: PathBuf,
    headers: PageHeaders,
}

impl WebApp {
    pub async fn open(folder: &Path) -> anyhow::Result<Self> {
        ensure!(
            tokio::fs::metadata(folder.join("index.html"))
                .await
                .is_ok_and(|page| page.is_file()),
            t!(WEB_APP_INCOMPLETE, folder = folder.display()).to_string()
        );
        let rules = folder.join(HEADER_RULES);
        let invalid = || t!(WEB_APP_HEADERS_INVALID, path = rules.display()).to_string();
        let text = tokio::fs::read_to_string(&rules)
            .await
            .with_context(invalid)?;
        Ok(Self {
            folder: folder.to_owned(),
            headers: PageHeaders::parse(&text).with_context(invalid)?,
        })
    }

    pub(crate) fn router(self) -> Router {
        Router::new()
            .fallback_service(ServeDir::new(self.folder))
            .layer(middleware::from_fn_with_state(
                Arc::new(self.headers),
                answer_page,
            ))
    }
}

async fn answer_page(
    State(headers): State<Arc<PageHeaders>>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = next.run(request).await;
    let keep = if path.starts_with(FILES_NAMED_BY_CONTENT) && !response.status().is_client_error() {
        KEEP_FOR_A_YEAR
    } else {
        ASK_EVERY_TIME
    };
    response.headers_mut().insert(CACHE_CONTROL, keep);
    headers.add_to(&path, response.headers_mut());
    response
}
