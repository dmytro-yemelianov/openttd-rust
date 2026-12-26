use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use transport_people::PeopleSimulator;
use transport_sim::kernel::context::KernelContext;
use transport_sim::kernel::driver::{DriverError, SubsystemDriver};
use transport_sim::kernel::intent::KernelIntent;
use transport_sim::kernel::phase::Phase;
use transport_types::{ServiceId, ServicePriority};

use crate::journal::JournalWriter;
use crate::{save_snapshot_envelope, SnapshotEnvelope};

/// Commands dispatched to the background persistence worker thread.
pub enum WorkerCommand {
    WriteSnapshot {
        envelope: Box<SnapshotEnvelope>,
        target_path: PathBuf,
        /// Recovery starts from this snapshot, so the journal may be trimmed
        trim_journal: bool,
        in_flight_flag: Arc<AtomicBool>,
    },
    AppendJournal {
        tick: u32,
        intents: Vec<KernelIntent>,
        journal_path: PathBuf,
    },
    Flush(SyncSender<()>),
    Terminate,
}

/// Background persistence worker that executes disk I/O, fsync, and atomic file replacement.
pub struct AsyncPersistenceWorker;

impl AsyncPersistenceWorker {
    /// Failures are written to `last_error`; the worker keeps running.
    pub fn spawn(
        rx: Receiver<WorkerCommand>,
        last_error: Arc<Mutex<Option<String>>>,
    ) -> JoinHandle<()> {
        thread::Builder::new()
            .name("transport-persistence-worker".into())
            .spawn(move || {
                let report = |what: &str, error: &dyn std::fmt::Display| {
                    *last_error.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(format!("{what}: {error}"));
                };
                let mut journal_writer: Option<(PathBuf, JournalWriter)> = None;
                let mut previous_snapshot_tick: Option<u32> = None;

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        WorkerCommand::WriteSnapshot {
                            envelope,
                            target_path,
                            trim_journal,
                            in_flight_flag,
                        } => {
                            if let Err(e) = save_snapshot_envelope(&envelope, &target_path) {
                                report("snapshot not saved", &e);
                            } else if trim_journal {
                                // The snapshot before this one is now the
                                // `.bak` that loading falls back to: keep
                                // what recovering from it would need.
                                let keep_from = previous_snapshot_tick;
                                previous_snapshot_tick = Some(envelope.world.tick.0);
                                if let (Some(tick), Some((_, writer))) =
                                    (keep_from, &mut journal_writer)
                                {
                                    if let Err(e) = writer.discard_before(tick) {
                                        report("journal not trimmed", &e);
                                    }
                                }
                            }
                            in_flight_flag.store(false, Ordering::SeqCst);
                        }
                        WorkerCommand::AppendJournal {
                            tick,
                            intents,
                            journal_path,
                        } => {
                            let writer = match &mut journal_writer {
                                Some((path, writer)) if *path == journal_path => writer,
                                _ => {
                                    match JournalWriter::open(&journal_path) {
                                        Ok(w) => &mut journal_writer.insert((journal_path, w)).1,
                                        Err(e) => {
                                            report("journal not opened", &e);
                                            continue;
                                        }
                                    }
                                }
                            };
                            if let Err(e) = writer.append(tick, intents) {
                                report("journal record not written", &e);
                            }
                        }
                        WorkerCommand::Flush(responder) => {
                            if let Some((_, writer)) = &mut journal_writer {
                                let _ = writer.sync_all();
                            }
                            let _ = responder.send(());
                        }
                        WorkerCommand::Terminate => {
                            if let Some((_, writer)) = &mut journal_writer {
                                let _ = writer.sync_all();
                            }
                            break;
                        }
                    }
                }
            })
            .expect("Failed to spawn transport persistence worker thread")
    }
}

/// Asynchronous persistence subsystem driver running during `Phase::Egress`.
pub struct AsyncPersistenceDriver {
    command_tx: Sender<WorkerCommand>,
    worker_handle: Option<JoinHandle<()>>,
    snapshot_path: PathBuf,
    journal_path: Option<PathBuf>,
    snapshot_interval_ticks: Option<u32>,
    pending_snapshot_request: Option<PathBuf>,
    snapshot_in_flight: Arc<AtomicBool>,
    people: Option<Arc<Mutex<PeopleSimulator>>>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl AsyncPersistenceDriver {
    /// Create a new asynchronous persistence driver with default snapshot path.
    pub fn new(snapshot_path: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let last_error = Arc::new(Mutex::new(None));
        let handle = AsyncPersistenceWorker::spawn(rx, Arc::clone(&last_error));
        Self {
            command_tx: tx,
            worker_handle: Some(handle),
            snapshot_path,
            journal_path: None,
            snapshot_interval_ticks: None,
            pending_snapshot_request: None,
            snapshot_in_flight: Arc::new(AtomicBool::new(false)),
            people: None,
            last_error,
        }
    }

    /// Enable append-only Write-Ahead Logging (WAL) to the specified path.
    ///
    /// Saving to the default snapshot path drops records that neither that
    /// snapshot nor its `.bak` needs. Without snapshots the log only grows.
    pub fn with_journal(mut self, journal_path: PathBuf) -> Self {
        self.journal_path = Some(journal_path);
        self
    }

    /// Include `people` in every snapshot. The kernel does not hold them, so
    /// without this snapshots are saved with nobody in them.
    pub fn with_people(mut self, people: Arc<Mutex<PeopleSimulator>>) -> Self {
        self.people = Some(people);
        self
    }

    /// The most recent background write failure, if any.
    pub fn last_error(&self) -> Option<String> {
        self.last_error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Set periodic snapshot interval in simulation ticks.
    pub fn with_snapshot_interval(mut self, ticks: u32) -> Self {
        self.snapshot_interval_ticks = Some(ticks);
        self
    }

    /// Explicitly request an asynchronous snapshot to be written on the next tick.
    pub fn request_snapshot(&mut self, path: PathBuf) {
        self.pending_snapshot_request = Some(path);
    }

    /// Synchronously flush all pending worker operations and wait for completion.
    pub fn flush_sync(&self) {
        let (sync_tx, sync_rx) = mpsc::sync_channel(1);
        if self.command_tx.send(WorkerCommand::Flush(sync_tx)).is_ok() {
            let _ = sync_rx.recv();
        }
    }
}

impl SubsystemDriver for AsyncPersistenceDriver {
    fn id(&self) -> ServiceId {
        ServiceId::Storage
    }

    fn priority(&self) -> ServicePriority {
        ServicePriority::LOW
    }

    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        if phase != Phase::Egress {
            return Ok(());
        }

        // 1. Stream committed intents to the Write-Ahead Log
        if let Some(j_path) = &self.journal_path {
            if !ctx.intents.is_empty() {
                let committed_intents: Vec<KernelIntent> =
                    ctx.intents.iter().map(|(_, i)| i.clone()).collect();
                let _ = self.command_tx.send(WorkerCommand::AppendJournal {
                    tick: ctx.tick.0,
                    intents: committed_intents,
                    journal_path: j_path.clone(),
                });
            }
        }

        // 2. Check if a snapshot should be scheduled
        let should_snapshot = if self.pending_snapshot_request.is_some() {
            true
        } else if let Some(interval) = self.snapshot_interval_ticks {
            ctx.tick.0 > 0 && (ctx.tick.0 % interval == 0)
        } else {
            false
        };

        if should_snapshot {
            // Coalesce: only queue if a snapshot is not already being
            // serialized/written. An explicit request stays pending until then.
            if !self.snapshot_in_flight.swap(true, Ordering::SeqCst) {
                let target_path = self
                    .pending_snapshot_request
                    .take()
                    .unwrap_or_else(|| self.snapshot_path.clone());
                let mut envelope = Box::new(match &self.people {
                    Some(people) => SnapshotEnvelope::from_world_and_people(
                        ctx.world,
                        &people.lock().unwrap_or_else(PoisonError::into_inner),
                    ),
                    None => SnapshotEnvelope::from_world_and_people(
                        ctx.world,
                        &PeopleSimulator::new(),
                    ),
                });
                // This tick's work is done but the kernel has not advanced
                // the counter yet; saved as-is, a restore would run it again.
                envelope.world.advance_tick();
                let _ = self.command_tx.send(WorkerCommand::WriteSnapshot {
                    envelope,
                    trim_journal: target_path == self.snapshot_path,
                    target_path,
                    in_flight_flag: Arc::clone(&self.snapshot_in_flight),
                });
            }
        }

        Ok(())
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

impl Drop for AsyncPersistenceDriver {
    fn drop(&mut self) {
        let _ = self.command_tx.send(WorkerCommand::Terminate);
        if let Some(handle) = self.worker_handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use transport_sim::kernel::Microkernel;
    use transport_world::map::MapSize;

    #[test]
    fn a_requested_snapshot_waits_for_the_one_in_flight() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wanted.json");
        let mut driver = AsyncPersistenceDriver::new(dir.path().join("save.json"));
        let in_flight = Arc::clone(&driver.snapshot_in_flight);
        in_flight.store(true, Ordering::SeqCst);
        driver.request_snapshot(path.clone());

        let mut kernel = Microkernel::new(MapSize::new(4, 4));
        kernel.register_driver(driver);
        kernel.tick().unwrap();
        in_flight.store(false, Ordering::SeqCst);
        kernel.tick().unwrap();
        drop(kernel); // joins the worker

        assert!(path.exists());
    }
}
