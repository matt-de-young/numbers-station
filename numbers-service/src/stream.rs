use std::pin::Pin;
use std::task::{Context, Poll, ready};

use tokio::sync::broadcast;
use tokio_stream::Stream;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tonic::Status;

use crate::proto::numbers::StreamStationResponse;

/// One listener's numbers. Instead of silently skipping numbers, it ends with
/// `RESOURCE_EXHAUSTED` if the listener falls too far behind, and with
/// `UNAVAILABLE` when the station is closed on shutdown.
pub(crate) struct StationStream {
    numbers: BroadcastStream<StreamStationResponse>,
    finished: bool,
}

impl StationStream {
    pub(crate) fn new(receiver: broadcast::Receiver<StreamStationResponse>) -> Self {
        Self {
            numbers: BroadcastStream::new(receiver),
            finished: false,
        }
    }
}

impl Stream for StationStream {
    type Item = Result<StreamStationResponse, Status>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.finished {
            return Poll::Ready(None);
        }
        let status = match ready!(Pin::new(&mut this.numbers).poll_next(cx)) {
            Some(Ok(number)) => return Poll::Ready(Some(Ok(number))),
            Some(Err(BroadcastStreamRecvError::Lagged(missed))) => {
                tracing::warn!(missed, "listener fell behind, ending its stream");
                Status::resource_exhausted(format!(
                    "listener fell behind and missed {missed} numbers"
                ))
            }
            None => Status::unavailable("server is shutting down"),
        };
        this.finished = true;
        Poll::Ready(Some(Err(status)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::Registry;
    use std::time::Duration;
    use tokio_stream::StreamExt;

    async fn next(stream: &mut StationStream) -> Option<Result<StreamStationResponse, Status>> {
        tokio::time::timeout(Duration::from_secs(1), stream.next())
            .await
            .expect("stream should not hang")
    }

    fn stream_for_new_station(registry: &Registry) -> StationStream {
        let id = registry.create(None).unwrap().station_id;
        StationStream::new(registry.subscribe(id).unwrap())
    }

    #[tokio::test]
    async fn lagging_listener_gets_resource_exhausted_then_end() {
        let registry = Registry::new(10);
        let mut stream = stream_for_new_station(&registry);

        for _ in 0..40 {
            registry.broadcast();
        }
        let status = next(&mut stream).await.unwrap().unwrap_err();
        assert_eq!(status.code(), tonic::Code::ResourceExhausted);
        assert!(next(&mut stream).await.is_none());
    }

    #[tokio::test]
    async fn closing_stations_ends_stream_with_unavailable() {
        let registry = Registry::new(10);
        let mut stream = stream_for_new_station(&registry);

        registry.close();
        let status = next(&mut stream).await.unwrap().unwrap_err();
        assert_eq!(status.code(), tonic::Code::Unavailable);
        assert!(next(&mut stream).await.is_none());
    }
}
