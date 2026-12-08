use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::{self, Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::station::Registry;

/// Broadcasts every second and removes inactive stations until `shutdown` is
/// cancelled. If this panics, it cancels `shutdown` so the server stops
/// instead of running without broadcasts.
pub(crate) async fn run(
    registry: Arc<Registry>,
    cleanup_interval: Duration,
    inactive_threshold: Duration,
    shutdown: CancellationToken,
) {
    let _cancel_on_exit = shutdown.clone().drop_guard();

    // Start on a whole wall-clock second. After a stall, skip the missed
    // numbers rather than bursting them out.
    let mut broadcast = time::interval_at(next_whole_second(), Duration::from_secs(1));
    broadcast.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut cleanup = time::interval(cleanup_interval);

    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            _ = broadcast.tick() => registry.broadcast(),
            _ = cleanup.tick() => registry.remove_inactive(inactive_threshold),
        }
    }
}

fn next_whole_second() -> Instant {
    let into_second = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    Instant::now() + Duration::from_secs(1).saturating_sub(Duration::from_nanos(into_second.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn broadcasts_every_second_and_removes_inactive_stations() {
        let registry = Arc::new(Registry::new(10));
        let id = registry.create(None).unwrap().station_id;
        let mut rx = registry.subscribe(id).unwrap();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run(
            Arc::clone(&registry),
            Duration::from_secs(10),
            Duration::from_secs(60),
            shutdown.clone(),
        ));

        let start = Instant::now();
        for _ in 0..5 {
            rx.recv().await.unwrap();
        }
        let elapsed = start.elapsed();
        assert!(
            elapsed > Duration::from_secs(4) && elapsed <= Duration::from_secs(5),
            "{elapsed:?}"
        );

        // Kept while listened to, removed within threshold + interval after.
        drop(rx);
        time::sleep(Duration::from_secs(55)).await;
        assert_eq!(registry.list().len(), 1);
        time::sleep(Duration::from_secs(20)).await;
        assert_eq!(registry.list().len(), 0);

        shutdown.cancel();
        task.await.unwrap();
    }
}
