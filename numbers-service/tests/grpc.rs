//! End-to-end tests: a real server on a local port, called with the generated
//! gRPC client.

use std::num::NonZeroUsize;
use std::time::Duration;

use numbers_service::proto::numbers::numbers_service_client::NumbersServiceClient;
use numbers_service::proto::numbers::{
    CreateStationRequest, ListStationsRequest, StreamStationRequest,
};
use numbers_service::{Config, ServeError, serve};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tonic::Code;
use tonic::transport::Channel;
use tonic_health::pb::HealthCheckRequest;
use tonic_health::pb::health_check_response::ServingStatus;
use tonic_health::pb::health_client::HealthClient;

/// Long enough for at least one broadcast (once per second).
const WAIT: Duration = Duration::from_secs(5);

struct TestServer {
    url: String,
    shutdown: oneshot::Sender<()>,
    handle: JoinHandle<Result<(), ServeError>>,
}

impl TestServer {
    async fn start(config: Config) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (shutdown, signal) = oneshot::channel();
        let handle = tokio::spawn(async move {
            serve(listener, &config, async {
                let _ = signal.await;
            })
            .await
        });
        Self {
            url,
            shutdown,
            handle,
        }
    }

    async fn client(&self) -> NumbersServiceClient<Channel> {
        NumbersServiceClient::connect(self.url.clone())
            .await
            .unwrap()
    }

    async fn shut_down(self) {
        self.shutdown.send(()).unwrap();
        timeout(WAIT, self.handle)
            .await
            .expect("server should shut down promptly")
            .unwrap()
            .unwrap();
    }
}

async fn create(client: &mut NumbersServiceClient<Channel>, seed: Option<i32>) -> i32 {
    let response = client.create_station(CreateStationRequest { seed }).await;
    response.unwrap().into_inner().station.unwrap().station_id
}

async fn listener_count(client: &mut NumbersServiceClient<Channel>) -> u32 {
    let response = client.list_stations(ListStationsRequest {}).await.unwrap();
    response.into_inner().stations[0].current_listeners
}

#[tokio::test]
async fn create_list_and_stream() {
    let server = TestServer::start(Config::default()).await;
    let mut client = server.client().await;

    let station_id = create(&mut client, Some(42)).await;
    assert_eq!(listener_count(&mut client).await, 0);

    let mut stream = client
        .stream_station(StreamStationRequest { station_id })
        .await
        .unwrap()
        .into_inner();
    let number = timeout(WAIT, stream.message())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(number.message.len(), 7);
    assert_eq!(listener_count(&mut client).await, 1);

    // Dropping the stream on the client side releases the listener.
    drop(stream);
    timeout(WAIT, async {
        while listener_count(&mut client).await != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("listener was not released");

    server.shut_down().await;
}

#[tokio::test]
async fn errors_map_to_grpc_status_codes() {
    let server = TestServer::start(Config {
        max_stations: NonZeroUsize::MIN,
        ..Config::default()
    })
    .await;
    let mut client = server.client().await;

    let negative_seed = client
        .create_station(CreateStationRequest { seed: Some(-1) })
        .await;
    assert_eq!(negative_seed.unwrap_err().code(), Code::InvalidArgument);

    create(&mut client, None).await;
    let over_limit = client
        .create_station(CreateStationRequest { seed: None })
        .await;
    assert_eq!(over_limit.unwrap_err().code(), Code::ResourceExhausted);

    // 0 is the proto3 default and never a real station id.
    let missing = client.stream_station(StreamStationRequest::default()).await;
    assert_eq!(missing.unwrap_err().code(), Code::NotFound);

    server.shut_down().await;
}

#[tokio::test]
async fn graceful_shutdown_ends_open_streams() {
    let server = TestServer::start(Config::default()).await;
    let mut client = server.client().await;
    let mut health = HealthClient::new(
        Channel::from_shared(server.url.clone())
            .unwrap()
            .connect()
            .await
            .unwrap(),
    );

    let station_id = create(&mut client, None).await;
    let mut stream = client
        .stream_station(StreamStationRequest { station_id })
        .await
        .unwrap()
        .into_inner();
    let mut watch = health
        .watch(HealthCheckRequest::default())
        .await
        .unwrap()
        .into_inner();
    let serving = watch.message().await.unwrap().unwrap();
    assert_eq!(serving.status, ServingStatus::Serving as i32);

    // Completes promptly although this client holds a stream and a watch.
    server.shut_down().await;

    let not_serving = watch.message().await.unwrap().unwrap();
    assert_eq!(not_serving.status, ServingStatus::NotServing as i32);
    assert!(watch.message().await.unwrap().is_none());

    let ended = loop {
        match stream.message().await {
            Ok(Some(_)) => {}
            Ok(None) => break None,
            Err(status) => break Some(status.code()),
        }
    };
    assert_eq!(ended, Some(Code::Unavailable));
}
