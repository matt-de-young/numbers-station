use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::task::JoinError;
use tokio_util::sync::CancellationToken;
use tonic::server::NamedService;
use tonic::transport::Server;
use tonic::transport::server::TcpIncoming;
use tonic_health::ServingStatus;
use tower_http::classify::{GrpcCode, GrpcErrorsAsFailures, SharedClassifier};
use tower_http::trace::TraceLayer;

use crate::config::Config;
use crate::proto;
use crate::proto::numbers::numbers_service_server::NumbersServiceServer;
use crate::service::NumbersStation;
use crate::station::Registry;
use crate::tasks;

/// Pings idle clients, so one that vanished without closing its connection
/// is detected and stops counting as a listener.
const HTTP2_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(30);
const HTTP2_KEEPALIVE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_STREAMS_PER_CONNECTION: u32 = 100;
const DRAIN_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("gRPC server error: {0}")]
    Transport(#[from] tonic::transport::Error),
    #[error("background task failed: {0}")]
    Task(#[from] JoinError),
}

/// Serves the numbers service, health checks and reflection on `listener`
/// until `shutdown` completes.
///
/// On shutdown, health switches to `NOT_SERVING`, station streams end with
/// `UNAVAILABLE`, and other in-flight requests get 10 seconds to finish.
/// Connections still open after that close when the runtime does.
///
/// # Errors
///
/// Returns an error if the server fails or the background task panics.
///
/// # Panics
///
/// Never in practice: the only `expect` is on the embedded descriptor sets.
pub async fn serve(
    listener: TcpListener,
    config: &Config,
    shutdown: impl Future<Output = ()> + Send,
) -> Result<(), ServeError> {
    let registry = Arc::new(Registry::new(config.max_stations.get()));
    let stop = CancellationToken::new();
    let background = tokio::spawn(tasks::run(
        Arc::clone(&registry),
        Duration::from_secs(config.cleanup_interval_secs.get()),
        Duration::from_secs(config.inactive_threshold_secs),
        stop.clone(),
    ));

    let (mut health, health_service) = tonic_health::server::health_reporter();
    health
        .set_serving::<NumbersServiceServer<NumbersStation>>()
        .await;

    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(proto::FILE_DESCRIPTOR_SET)
        .register_encoded_file_descriptor_set(tonic_health::pb::FILE_DESCRIPTOR_SET)
        .build_v1()
        .expect("embedded descriptor sets are valid");

    let signal = {
        let registry = Arc::clone(&registry);
        let stop = stop.clone();
        async move {
            // `stop` is also cancelled if the background task panics.
            tokio::select! {
                () = shutdown => {}
                () = stop.cancelled() => {}
            }
            tracing::info!("shutting down");
            // Clearing a status ends its `Watch` streams after they see
            // NOT_SERVING; closing the stations ends their streams. Otherwise
            // both would hold up the shutdown.
            for service in ["", NumbersServiceServer::<NumbersStation>::NAME] {
                health
                    .set_service_status(service, ServingStatus::NotServing)
                    .await;
                health.clear_service_status(service).await;
            }
            registry.close();
            stop.cancel();
        }
    };

    // Client errors, and the UNAVAILABLE that ends streams on shutdown, are
    // expected, so don't log them as failures. Keep in sync with
    // `From<StationError> for Status`.
    let classifier = GrpcErrorsAsFailures::new()
        .with_success(GrpcCode::InvalidArgument)
        .with_success(GrpcCode::NotFound)
        .with_success(GrpcCode::ResourceExhausted)
        .with_success(GrpcCode::Unavailable);

    let served = Server::builder()
        .http2_keepalive_interval(Some(HTTP2_KEEPALIVE_INTERVAL))
        .http2_keepalive_timeout(Some(HTTP2_KEEPALIVE_TIMEOUT))
        .max_concurrent_streams(MAX_STREAMS_PER_CONNECTION)
        .layer(TraceLayer::new(SharedClassifier::new(classifier)))
        .add_service(reflection)
        .add_service(health_service)
        .add_service(NumbersServiceServer::new(NumbersStation(registry)))
        .serve_with_incoming_shutdown(TcpIncoming::from(listener), signal);
    let served = tokio::select! {
        result = served => result,
        () = async {
            stop.cancelled().await;
            tokio::time::sleep(DRAIN_TIMEOUT).await;
        } => {
            tracing::warn!("requests still in flight after {DRAIN_TIMEOUT:?}, not waiting for them");
            Ok(())
        }
    };

    stop.cancel();
    background.await?;
    served?;
    tracing::info!("shutdown complete");
    Ok(())
}
