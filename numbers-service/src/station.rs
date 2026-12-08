use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use prost_types::Timestamp;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use tokio::sync::broadcast;
use tokio::time::Instant;
use tonic::Status;

use crate::proto::numbers::{Station as StationInfo, StreamStationResponse};

/// Numbers buffered per listener before it counts as lagging.
const BROADCAST_CAPACITY: usize = 16;

#[derive(Debug, thiserror::Error)]
pub(crate) enum StationError {
    #[error("station {0} not found")]
    NotFound(i32),
    #[error("maximum number of stations ({0}) reached")]
    CapacityReached(usize),
    #[error("seed must not be negative, got {0}")]
    NegativeSeed(i32),
}

impl From<StationError> for Status {
    fn from(err: StationError) -> Self {
        let message = err.to_string();
        match err {
            StationError::NotFound(_) => Status::not_found(message),
            StationError::CapacityReached(_) => Status::resource_exhausted(message),
            StationError::NegativeSeed(_) => Status::invalid_argument(message),
        }
    }
}

#[derive(Debug)]
struct Station {
    created_at: Timestamp,
    rng: ChaCha8Rng,
    sender: broadcast::Sender<StreamStationResponse>,
    /// When the station last had a listener (to within a second).
    last_active: Instant,
}

impl Station {
    fn info(&self, station_id: i32) -> StationInfo {
        StationInfo {
            station_id,
            created_at: Some(self.created_at),
            // Each open stream holds one receiver.
            current_listeners: u32::try_from(self.sender.receiver_count()).unwrap_or(u32::MAX),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Registry {
    stations: Mutex<BTreeMap<i32, Station>>,
    max_stations: usize,
}

impl Registry {
    pub(crate) fn new(max_stations: usize) -> Self {
        Self {
            stations: Mutex::new(BTreeMap::new()),
            max_stations,
        }
    }

    /// Every critical section leaves the map consistent, so a poisoned lock is
    /// safe to keep using.
    fn stations(&self) -> MutexGuard<'_, BTreeMap<i32, Station>> {
        self.stations.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn create(&self, seed: Option<i32>) -> Result<StationInfo, StationError> {
        let seed = match seed {
            Some(seed) => u64::try_from(seed).map_err(|_| StationError::NegativeSeed(seed))?,
            None => rand::random(),
        };
        let station = Station {
            created_at: SystemTime::now().into(),
            rng: ChaCha8Rng::seed_from_u64(seed),
            sender: broadcast::Sender::new(BROADCAST_CAPACITY),
            last_active: Instant::now(),
        };

        // Check, pick an id and insert under one lock, so concurrent creates
        // can't exceed the limit or reuse an id.
        let mut stations = self.stations();
        if stations.len() >= self.max_stations {
            return Err(StationError::CapacityReached(self.max_stations));
        }
        // Ids start at 1 because 0 is the proto3 default.
        let mut rng = rand::rng();
        let station_id = loop {
            let id = rng.random_range(1..=i32::MAX);
            if !stations.contains_key(&id) {
                break id;
            }
        };
        let info = station.info(station_id);
        stations.insert(station_id, station);
        Ok(info)
    }

    pub(crate) fn list(&self) -> Vec<StationInfo> {
        self.stations()
            .iter()
            .map(|(&id, station)| station.info(id))
            .collect()
    }

    pub(crate) fn subscribe(
        &self,
        station_id: i32,
    ) -> Result<broadcast::Receiver<StreamStationResponse>, StationError> {
        let mut stations = self.stations();
        let station = stations
            .get_mut(&station_id)
            .ok_or(StationError::NotFound(station_id))?;
        station.last_active = Instant::now();
        Ok(station.sender.subscribe())
    }

    /// Sends every station's next number. Stations advance even with no
    /// listeners, so their sequence follows time, not who is listening.
    pub(crate) fn broadcast(&self) {
        let now = Instant::now();
        for station in self.stations().values_mut() {
            let message = gen_number(&mut station.rng);
            // `send` fails only when nobody is listening.
            if station
                .sender
                .send(StreamStationResponse { message })
                .is_ok()
            {
                station.last_active = now;
            }
        }
    }

    /// Removes stations that have had no listeners for `threshold`.
    pub(crate) fn remove_inactive(&self, threshold: Duration) {
        let now = Instant::now();
        self.stations().retain(|&station_id, station| {
            let active = station.sender.receiver_count() > 0
                || now.duration_since(station.last_active) < threshold;
            if !active {
                tracing::info!(station_id, "removing inactive station");
            }
            active
        });
    }

    /// Removes every station, which ends all open streams.
    pub(crate) fn close(&self) {
        self.stations().clear();
    }
}

/// A 7-digit number, e.g. `"0412345"`.
fn gen_number(rng: &mut impl RngExt) -> String {
    format!("{:07}", rng.random_range(0..10_000_000_u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    /// If these change, every seeded station's sequence has changed.
    const SEED_42_NUMBERS: [&str; 3] = ["2240807", "6818961", "1463862"];

    #[test]
    fn seeded_station_broadcasts_golden_sequence() {
        let registry = Registry::new(10);
        let station = registry.create(Some(42)).unwrap();
        let mut rx = registry.subscribe(station.station_id).unwrap();

        for expected in SEED_42_NUMBERS {
            registry.broadcast();
            assert_eq!(rx.try_recv().unwrap().message, expected);
        }
    }

    #[test]
    fn create_accepts_zero_seed_and_rejects_negative_seed() {
        let registry = Registry::new(10);
        assert!(registry.create(Some(0)).is_ok());
        assert!(matches!(
            registry.create(Some(-1)),
            Err(StationError::NegativeSeed(-1))
        ));
    }

    #[test]
    fn concurrent_creates_never_exceed_max_stations() {
        const THREADS: usize = 8;
        // The race window is tiny, so try many times.
        for _ in 0..500 {
            let registry = Registry::new(1);
            let barrier = Barrier::new(THREADS);
            std::thread::scope(|scope| {
                for _ in 0..THREADS {
                    scope.spawn(|| {
                        barrier.wait();
                        let _ = registry.create(None);
                    });
                }
            });
            assert_eq!(registry.list().len(), 1);
        }
    }

    #[test]
    fn listener_count_follows_receivers() {
        let registry = Registry::new(10);
        let id = registry.create(None).unwrap().station_id;
        let listeners = || registry.list()[0].current_listeners;

        let first = registry.subscribe(id).unwrap();
        let second = registry.subscribe(id).unwrap();
        assert_eq!(listeners(), 2);
        drop(first);
        drop(second);
        assert_eq!(listeners(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn inactivity_is_measured_from_when_the_last_listener_left() {
        let threshold = Duration::from_secs(3600);
        let registry = Registry::new(10);
        let id = registry.create(None).unwrap().station_id;

        // A listener stays for two hours, longer than the threshold.
        let listener = registry.subscribe(id).unwrap();
        tokio::time::advance(Duration::from_secs(7200)).await;
        registry.remove_inactive(threshold);
        assert_eq!(registry.list().len(), 1);
        registry.broadcast();
        drop(listener);

        tokio::time::advance(Duration::from_secs(3599)).await;
        registry.remove_inactive(threshold);
        assert_eq!(registry.list().len(), 1);

        tokio::time::advance(Duration::from_secs(1)).await;
        registry.remove_inactive(threshold);
        assert_eq!(registry.list().len(), 0);
    }
}
