use std::sync::Arc;

use tonic::{Request, Response, Status};

use crate::proto::numbers::numbers_service_server::NumbersService;
use crate::proto::numbers::{
    CreateStationRequest, CreateStationResponse, ListStationsRequest, ListStationsResponse,
    StreamStationRequest,
};
use crate::station::Registry;
use crate::stream::StationStream;

#[derive(Debug)]
pub(crate) struct NumbersStation(pub(crate) Arc<Registry>);

#[tonic::async_trait]
impl NumbersService for NumbersStation {
    type StreamStationStream = StationStream;

    async fn list_stations(
        &self,
        _request: Request<ListStationsRequest>,
    ) -> Result<Response<ListStationsResponse>, Status> {
        Ok(Response::new(ListStationsResponse {
            stations: self.0.list(),
        }))
    }

    async fn create_station(
        &self,
        request: Request<CreateStationRequest>,
    ) -> Result<Response<CreateStationResponse>, Status> {
        let station = self.0.create(request.into_inner().seed)?;
        tracing::info!(station_id = station.station_id, "station created");
        Ok(Response::new(CreateStationResponse {
            station: Some(station),
        }))
    }

    async fn stream_station(
        &self,
        request: Request<StreamStationRequest>,
    ) -> Result<Response<Self::StreamStationStream>, Status> {
        let receiver = self.0.subscribe(request.into_inner().station_id)?;
        Ok(Response::new(StationStream::new(receiver)))
    }
}
