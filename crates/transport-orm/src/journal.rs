use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use transport_sim::kernel::intent::KernelIntent;
use transport_sim::World;
use transport_types::{CapabilityToken, Ticks};

/// Magic bytes at the start of every WAL frame: b"TPWA" (Transport Write-Ahead).
pub const WAL_MAGIC: [u8; 4] = [0x54, 0x50, 0x57, 0x41];

/// Compute standard IEEE 802.3 CRC32 checksum over byte slice.
pub fn compute_crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A discrete record in the Write-Ahead Log capturing committed intents for a tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalRecord {
    pub sequence_number: u64,
    pub tick: u32,
    pub intents: Vec<KernelIntent>,
}

/// Header for framed on-disk binary format (24 bytes fixed size).
/// Layout:
/// - 4 bytes: Magic (b"TPWA")
/// - 8 bytes: Sequence number (u64 LE)
/// - 4 bytes: Tick (u32 LE)
/// - 4 bytes: Payload length (u32 LE)
/// - 4 bytes: CRC32 checksum of payload (u32 LE)
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct FrameHeader {
    pub sequence_number: u64,
    pub tick: u32,
    pub payload_len: u32,
    pub checksum: u32,
}

impl FrameHeader {
    pub const SIZE: usize = 24;

    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0u8; Self::SIZE];
        bytes[0..4].copy_from_slice(&WAL_MAGIC);
        bytes[4..12].copy_from_slice(&self.sequence_number.to_le_bytes());
        bytes[12..16].copy_from_slice(&self.tick.to_le_bytes());
        bytes[16..20].copy_from_slice(&self.payload_len.to_le_bytes());
        bytes[20..24].copy_from_slice(&self.checksum.to_le_bytes());
        bytes
    }

    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Option<Self> {
        if bytes[0..4] != WAL_MAGIC {
            return None;
        }
        let seq = u64::from_le_bytes(bytes[4..12].try_into().unwrap());
        let tick = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        let len = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
        let crc = u32::from_le_bytes(bytes[20..24].try_into().unwrap());
        Some(Self {
            sequence_number: seq,
            tick,
            payload_len: len,
            checksum: crc,
        })
    }
}

/// Append-only Write-Ahead Log writer with automatic framing and checksumming.
pub struct JournalWriter {
    path: PathBuf,
    file: File,
    next_sequence: u64,
}

impl JournalWriter {
    /// Open or create an append-only WAL file.
    ///
    /// A reader stops at the first damaged frame, so anything appended after
    /// one would be lost. Bytes from that point on are moved to
    /// `<path>.corrupt` before writing continues.
    pub fn open<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let path = path.as_ref();
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(path)?;

        let (records, valid_len) = read_valid_records(&mut file)?;
        if valid_len < file.metadata()?.len() {
            let mut damaged = Vec::new();
            file.seek(SeekFrom::Start(valid_len))?;
            file.read_to_end(&mut damaged)?;
            let mut aside = path.as_os_str().to_owned();
            aside.push(".corrupt");
            let mut aside = OpenOptions::new().create(true).append(true).open(aside)?;
            aside.write_all(&damaged)?;
            aside.sync_all()?;
            file.set_len(valid_len)?;
            file.sync_all()?;
        }
        Ok(Self {
            path: path.to_path_buf(),
            file,
            next_sequence: records.last().map_or(0, |r| r.sequence_number + 1),
        })
    }

    /// Append a batch of committed intents to the WAL.
    pub fn append(&mut self, tick: u32, intents: Vec<KernelIntent>) -> io::Result<u64> {
        if intents.is_empty() {
            return Ok(self.next_sequence);
        }

        let record = JournalRecord {
            sequence_number: self.next_sequence,
            tick,
            intents,
        };

        let payload = serde_json::to_vec(&record)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let checksum = compute_crc32(&payload);

        let header = FrameHeader {
            sequence_number: self.next_sequence,
            tick,
            payload_len: payload.len() as u32,
            checksum,
        };

        let start = self.file.metadata()?.len();
        let mut frame = header.to_bytes().to_vec();
        frame.extend_from_slice(&payload);
        if let Err(e) = self.file.write_all(&frame) {
            // Do not leave half a frame for later appends to land behind.
            self.file.set_len(start)?;
            return Err(e);
        }

        let assigned_seq = self.next_sequence;
        self.next_sequence += 1;
        Ok(assigned_seq)
    }

    /// Drop records from before `tick`. The rest is written to a new file
    /// that replaces the journal, so a crash leaves either one complete.
    pub fn discard_before(&mut self, tick: u32) -> io::Result<()> {
        let mut tmp_path = self.path.as_os_str().to_owned();
        tmp_path.push(".tmp");
        let mut kept = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&tmp_path)?;
        kept.set_len(0)?; // left over from an interrupted trim

        self.file.seek(SeekFrom::Start(0))?;
        let mut reader = BufReader::new(&mut self.file);
        let mut writer = BufWriter::new(&mut kept);
        let mut header_buf = [0u8; FrameHeader::SIZE];
        // `open` and `append` leave only whole frames in the file.
        while !reader.fill_buf()?.is_empty() {
            reader.read_exact(&mut header_buf)?;
            let header = FrameHeader::from_bytes(&header_buf).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "damaged journal frame")
            })?;
            let len = u64::from(header.payload_len);
            let copied = if header.tick < tick {
                io::copy(&mut (&mut reader).take(len), &mut io::sink())?
            } else {
                writer.write_all(&header_buf)?;
                io::copy(&mut (&mut reader).take(len), &mut writer)?
            };
            if copied != len {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
        writer.flush()?;
        drop(writer);
        kept.sync_all()?;
        std::fs::rename(&tmp_path, &self.path)?;
        self.file = kept;

        // Make the rename itself durable; directories cannot be synced on Windows.
        #[cfg(unix)]
        if let Some(dir) = self.path.parent() {
            let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
            File::open(dir)?.sync_all()?;
        }
        Ok(())
    }

    /// Force synchronous flush and sync to disk.
    pub fn sync_all(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }
}

/// Validating reader for recovering records from a Write-Ahead Log.
pub struct JournalReader {
    file: File,
}

impl JournalReader {
    pub fn open<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let file = File::open(path)?;
        Ok(Self { file })
    }

    /// Read all valid records up to the first corruption or unexpected EOF.
    pub fn read_all_valid(&mut self) -> io::Result<Vec<JournalRecord>> {
        Ok(read_valid_records(&mut self.file)?.0)
    }
}

/// Read frames from the start until the first damaged or incomplete one.
/// Returns the records and the byte length they occupy.
fn read_valid_records(file: &mut File) -> io::Result<(Vec<JournalRecord>, u64)> {
    let file_len = file.metadata()?.len();
    file.seek(SeekFrom::Start(0))?;
    let mut reader = BufReader::new(file);
    let mut records = Vec::new();
    let mut valid_len = 0u64;
    let mut header_buf = [0u8; FrameHeader::SIZE];

    while valid_len + FrameHeader::SIZE as u64 <= file_len {
        reader.read_exact(&mut header_buf)?;
        let Some(header) = FrameHeader::from_bytes(&header_buf) else {
            break;
        };
        // The length is not covered by the checksum: bound it by the file
        // before allocating.
        let end = valid_len + FrameHeader::SIZE as u64 + u64::from(header.payload_len);
        if end > file_len {
            break;
        }
        let mut payload = vec![0u8; header.payload_len as usize];
        reader.read_exact(&mut payload)?;
        if compute_crc32(&payload) != header.checksum {
            break;
        }
        let Ok(record) = serde_json::from_slice::<JournalRecord>(&payload) else {
            break;
        };
        records.push(record);
        valid_len = end;
    }
    Ok((records, valid_len))
}

/// Apply a journaled intent to `world`, whose tick must be the record's tick.
pub fn apply_intent_to_world(world: &mut World, intent: &KernelIntent) {
    match intent {
        KernelIntent::CommandApplied(command) => {
            // Only commands that were authorized and succeeded are journaled.
            let sale_tick = Ticks(world.tick.0.saturating_add(1));
            world.execute_command(command, CapabilityToken::System, sale_tick);
        }
        KernelIntent::VehicleProgressed(progress) => world.restore_vehicle_progress(progress),
        KernelIntent::CargoServiced(service) => world.restore_cargo_service(service),
        _ => {
            world.apply_intent(intent);
        }
    }
}

/// Replay journal records onto a world, leaving it at the end of the last one.
///
/// Records from before `world.tick` are already part of the world and are
/// skipped, so a snapshot can be combined with a journal that predates it.
///
/// The journal holds commands, staged intents, order progress and cargo moved
/// by drivers. What `AiCompanyDriver` builds and how `TownEconomyDriver` grows
/// towns is not in it and comes back only as of the snapshot.
pub fn replay_journal(mut world: World, records: &[JournalRecord]) -> World {
    world.rebuild_derived_indexes();
    let start = world.tick.0;
    for record in records.iter().filter(|r| r.tick >= start) {
        world.tick = Ticks(record.tick);
        // As in the kernel: direct changes happen before `Phase::Commit`.
        let (applied, staged): (Vec<_>, Vec<_>) =
            record.intents.iter().partition(|i| i.is_already_applied());
        for intent in applied.into_iter().chain(staged) {
            apply_intent_to_world(&mut world, intent);
        }
        world.advance_tick();
    }
    world.rebuild_derived_indexes();
    world
}
