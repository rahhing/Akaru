use std::{sync::Arc, time::Duration};

use akaru_servers::{ServerSession, duration_millis};

use crate::{
    App, MediaDuration, MediaError,
    media::{Media, MediaProfile},
};

impl App {
    pub(crate) fn media_profile(&self) -> Result<(Arc<Media>, Arc<MediaProfile>), MediaError> {
        let media = self.media.clone().ok_or(MediaError::Synthetic)?;
        let active = self
            .scope
            .current_profile()
            .ok_or(MediaError::ProfileRequired)?;

        let profile = media.activate(Some(active)).ok_or(crate::ScopeClosed)?;

        Ok((media, profile))
    }

    pub(crate) async fn with_media<T, F>(
        &self,
        work: impl FnOnce(Arc<Media>, Arc<MediaProfile>) -> F,
    ) -> Result<T, MediaError>
    where
        F: Future<Output = Result<T, MediaError>> + Send + 'static,
        T: Send + 'static,
    {
        let (media, profile) = self.media_profile()?;

        let task = work(media, profile.clone());

        profile.run(task).await
    }
}

pub(crate) async fn scoped_read<T>(
    scope: &akaru_core::ViewScope,
    read: impl Future<Output = T>,
) -> Option<T> {
    let cancelled = scope.cancellation();

    tokio::select! {
        biased;
        ()=cancelled.cancelled()=>None,
        result=read=>Some(result),
    }
}

pub(crate) fn capability(session: &ServerSession, capability: &'static str) -> MediaError {
    MediaError::Capability {
        server: session.id.clone(),
        capability,
    }
}

pub(crate) fn media_time(time: Duration) -> MediaDuration {
    MediaDuration::from_millis(duration_millis(time))
}

#[cfg(test)]
mod tests {
    use super::scoped_read;
    use crate::App;

    #[test]
    fn scoped_reads_drop_pending_work_on_navigation_or_profile_cancellation() {
        use futures_util::FutureExt;

        let app = App::synthetic().unwrap();
        let scope = app.tracking().unwrap().scope.child();
        let (guard, rx) = tokio::sync::oneshot::channel::<()>();
        let pending = async move {
            let _guard = guard;
            std::future::pending::<()>().await
        };

        assert!(scoped_read(&scope, pending).now_or_never().is_none());
        assert!(rx.now_or_never().unwrap().is_err());

        let mut pending = Box::pin(scoped_read(&scope, std::future::pending::<()>()));

        assert!(pending.as_mut().now_or_never().is_none());

        scope.cancellation().cancel();

        assert_eq!(pending.now_or_never(), Some(None));
    }
}
