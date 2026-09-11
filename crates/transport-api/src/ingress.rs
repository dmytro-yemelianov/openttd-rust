use std::cmp::Ordering;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::Mutex;
use transport_sim::Command;
use transport_types::{CapabilityToken, CompanyID};

/// Maximum number of client commands admitted per simulation tick.
pub const MAX_INGRESS_PER_TICK: usize = 256;

/// Default maximum capacity for the staging command queue.
pub const DEFAULT_MAX_QUEUE_CAPACITY: usize = 4096;

/// Policy applied when the incoming command queue exceeds capacity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowPolicy {
    /// Reject new incoming commands when queue is full.
    RejectNew,
    /// Evict the oldest pending command to admit the newest command.
    EvictOldest,
}

/// Errors returned during command ingress submission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IngressError {
    /// The staging queue has reached maximum capacity and cannot admit new commands.
    QueueFull,
}

impl std::fmt::Display for IngressError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::QueueFull => write!(f, "Ingress queue is at maximum capacity"),
        }
    }
}

impl std::error::Error for IngressError {}

/// A client command submitted from external actors (UI, network, CLI, AI agents).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientCommand {
    /// Monotonic sequence number from the client.
    pub sequence: u64,
    /// Target company ID on whose behalf this command is executed.
    pub company_id: CompanyID,
    /// Simulation command payload.
    pub command: Command,
    /// Capability token granting permission for the execution.
    pub capability_token: CapabilityToken,
    /// Internal arrival sequence for stable deterministic tie-breaking.
    pub arrival_id: u64,
}

impl Ord for ClientCommand {
    fn cmp(&self, other: &Self) -> Ordering {
        // Deterministic total ordering:
        // 1. Primary: sequence number
        // 2. Secondary: company_id
        // 3. Tertiary: arrival_id
        self.sequence
            .cmp(&other.sequence)
            .then_with(|| self.company_id.0.cmp(&other.company_id.0))
            .then_with(|| self.arrival_id.cmp(&other.arrival_id))
    }
}

impl PartialOrd for ClientCommand {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Thread-safe bounded staging queue for incoming client commands.
pub struct CommandQueue {
    counter: AtomicU64,
    pending: Mutex<Vec<ClientCommand>>,
    capacity: usize,
    overflow_policy: OverflowPolicy,
    dropped_count: AtomicU64,
}

impl Default for CommandQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl CommandQueue {
    /// Create a new command staging queue with default capacity (4096) and RejectNew policy.
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_MAX_QUEUE_CAPACITY)
    }

    /// Create a new command staging queue with specified capacity.
    pub fn with_capacity(capacity: usize) -> Self {
        Self::with_policy(capacity, OverflowPolicy::RejectNew)
    }

    /// Create a new command staging queue with specified capacity and overflow policy.
    pub fn with_policy(capacity: usize, overflow_policy: OverflowPolicy) -> Self {
        assert!(capacity > 0, "Capacity must be greater than zero");
        Self {
            counter: AtomicU64::new(0),
            pending: Mutex::new(Vec::with_capacity(std::cmp::min(capacity, 1024))),
            capacity,
            overflow_policy,
            dropped_count: AtomicU64::new(0),
        }
    }

    /// Maximum capacity of the staging queue.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Active overflow policy.
    pub fn overflow_policy(&self) -> OverflowPolicy {
        self.overflow_policy
    }

    /// Total count of commands dropped due to queue overflow.
    pub fn dropped_count(&self) -> u64 {
        self.dropped_count.load(AtomicOrdering::Acquire)
    }

    /// Attempt to submit a command with bounded capacity check.
    ///
    /// Returns the allocated wait-free arrival ID on success, or an `IngressError`
    /// if the queue is full and policy is `RejectNew`.
    pub fn try_submit(
        &self,
        sequence: u64,
        company_id: CompanyID,
        command: Command,
        capability_token: CapabilityToken,
    ) -> Result<u64, IngressError> {
        let arrival_id = self.counter.fetch_add(1, AtomicOrdering::SeqCst);
        let cmd = ClientCommand {
            sequence,
            company_id,
            command,
            capability_token,
            arrival_id,
        };

        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());

        if pending.len() >= self.capacity {
            match self.overflow_policy {
                OverflowPolicy::RejectNew => {
                    self.dropped_count.fetch_add(1, AtomicOrdering::Relaxed);
                    return Err(IngressError::QueueFull);
                }
                OverflowPolicy::EvictOldest => {
                    if !pending.is_empty() {
                        pending.remove(0);
                        self.dropped_count.fetch_add(1, AtomicOrdering::Relaxed);
                    }
                }
            }
        }

        pending.push(cmd);
        Ok(arrival_id)
    }

    /// Submit a command to the staging queue.
    ///
    /// If the queue is at capacity under `RejectNew`, increments dropped counter
    /// and drops the command while returning the allocated arrival sequence.
    pub fn submit(
        &self,
        sequence: u64,
        company_id: CompanyID,
        command: Command,
        capability_token: CapabilityToken,
    ) -> u64 {
        match self.try_submit(sequence, company_id, command, capability_token) {
            Ok(arrival_id) => arrival_id,
            Err(_) => self.counter.load(AtomicOrdering::SeqCst),
        }
    }

    /// Drain up to `MAX_INGRESS_PER_TICK` commands for the upcoming tick,
    /// sorted deterministically by `(sequence, company_id, arrival_id)`.
    pub fn drain_for_tick(&self) -> Vec<ClientCommand> {
        self.drain_batch(MAX_INGRESS_PER_TICK)
    }

    /// Drain up to `max_count` commands, sorted deterministically.
    pub fn drain_batch(&self, max_count: usize) -> Vec<ClientCommand> {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if pending.is_empty() {
            return Vec::new();
        }

        // Sort pending commands to guarantee deterministic total order
        pending.sort_unstable();

        let count = std::cmp::min(pending.len(), max_count);
        let drained: Vec<ClientCommand> = pending.drain(0..count).collect();

        drained
    }

    /// Total count of currently pending commands in the staging queue.
    pub fn pending_count(&self) -> usize {
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}
