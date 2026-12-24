//! The model download: HTTP only. Where it may come from and what is kept is decided by the core
//! (`dictation::model`).

use std::time::Duration;

use hangar_note_core::dictation::model::{self, ModelError, ModelId, ModelWriter};
use hangar_note_core::dictation::{DictationError, DictationService};

/// Only Hugging Face and its download CDN, https, a few hops.
fn client() -> Result<reqwest::Client, ModelError> {
    // rustls has no default crypto provider here; a second install is refused and fine.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        let url = attempt.url();
        let allowed = model::allowed_source(url.scheme(), url.host_str().unwrap_or(""))
            && attempt.previous().len() < 5;
        if allowed {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    reqwest::Client::builder()
        .user_agent(concat!("HangarNote/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        // The whole download: a server that trickles cannot keep it open for good.
        .timeout(Duration::from_secs(60 * 60))
        .https_only(true)
        .redirect(policy)
        .build()
        .map_err(|_| ModelError::Network)
}

async fn fetch(
    service: &DictationService,
    id: ModelId,
    mut writer: ModelWriter,
) -> Result<(), ModelError> {
    let spec = model::spec(id);
    let mut response = client()?
        .get(model::url(spec))
        .send()
        .await
        .map_err(|_| ModelError::Network)?;
    if !response.status().is_success() {
        return Err(ModelError::Http(response.status().as_u16()));
    }
    while let Some(chunk) = response.chunk().await.map_err(|_| ModelError::Network)? {
        if service.install_cancelled() {
            // The writer removes its partial file as it goes.
            return Err(ModelError::Network);
        }
        let received = writer.write(&chunk)?;
        service.install_progress(received, spec.bytes);
    }
    writer.finish().map(|_| ())
}

/// Downloads `id` and reports progress through `service`. Consent happens in the window before it
/// asks for this.
pub async fn install(service: &DictationService, id: ModelId) -> Result<(), DictationError> {
    let writer = service.begin_install(id)?;
    let result = fetch(service, id, writer).await;
    service.end_install(id, &result);
    // Given up by the person: nothing to report.
    if service.install_cancelled() {
        return Ok(());
    }
    result.map_err(DictationError::from)
}
