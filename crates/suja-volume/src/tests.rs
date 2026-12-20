use super::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

struct Fake {
    sink: RefCell<Sink>,
    approved: Cell<bool>,
    swap: bool,
    drift: bool,
    calls: Cell<u32>,
    path: PathBuf,
}

impl Fake {
    fn new(test: &str) -> Self {
        Self {
            sink: RefCell::new(Sink {
                name: "test".into(),
                index: 2,
                serial: 101,
                level: 32768,
                muted: false,
            }),
            approved: Cell::new(true),
            swap: false,
            drift: false,
            calls: Cell::new(0),
            path: std::env::temp_dir().join(format!("suja-vol-{}-{test}", std::process::id())),
        }
    }
}
impl Drop for Fake {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

impl Device for Fake {
    async fn snapshot(&self) -> Result<Sink, Error> {
        Ok(self.sink.borrow().clone())
    }
    async fn approve(&self, _: &Sink, _: u32) -> bool {
        if self.swap {
            self.sink.borrow_mut().serial += 1;
        }
        self.approved.replace(false)
    }
    async fn set(&self, target: &Sink) -> bool {
        self.calls.set(self.calls.get() + 1);
        if let Ok(reader) = rusqlite::Connection::open(self.path.join("operations.db")) {
            let pending: Result<u32, _> = reader.query_row(
                "SELECT count(*) FROM operations WHERE status='pending'",
                [],
                |row| row.get(0),
            );
            assert_eq!(pending.ok(), Some(1));
        } else {
            return false;
        }
        self.sink.borrow_mut().level = target.level + u32::from(self.drift);
        true
    }
}

#[test]
fn only_direct_absolute_commands() {
    assert_eq!(intent("set volume to 30 percent"), Some(Intent::Set(30)));
    for invalid in [
        "set volume to +2%",
        "set volume to 101%",
        "set volume to 3% and send email",
        "yes",
        "set volume to 0.7",
    ] {
        assert!(!matches!(intent(invalid), Some(Intent::Set(_))));
    }
}

#[tokio::test]
async fn approval_is_consumed_and_undo_checks_state() -> Result<(), Error> {
    let device = Fake::new("undo");
    let mut journal = Journal::open(&device.path)?;
    let mut executor = Executor::default();
    let cancel = CancellationToken::new();
    let result = executor
        .execute(&mut journal, &device, "test", Intent::Set(40), &cancel)
        .await?;
    assert!(result.contains("verified"));
    executor
        .execute(&mut journal, &device, "test", Intent::Set(60), &cancel)
        .await?;
    assert_eq!(device.calls.get(), 1);
    device.approved.set(true);
    let before = device.sink.borrow().level;
    device.sink.borrow_mut().level += 1;
    assert!(
        executor
            .execute(&mut journal, &device, "test", Intent::Undo, &cancel)
            .await
            .is_err()
    );
    device.sink.borrow_mut().level = before;
    executor
        .execute(&mut journal, &device, "test", Intent::Undo, &cancel)
        .await?;
    assert_eq!(device.sink.borrow().level, 32768);
    Ok(())
}

#[tokio::test]
async fn swapped_serial_and_missing_grant_block_dispatch() -> Result<(), Error> {
    let mut device = Fake::new("swap");
    device.swap = true;
    let mut journal = Journal::open(&device.path)?;
    for grant in ["unknown", "test"] {
        assert!(
            Executor::default()
                .execute(
                    &mut journal,
                    &device,
                    grant,
                    Intent::Set(10),
                    &CancellationToken::new()
                )
                .await
                .is_err()
        );
    }
    assert_eq!(device.calls.get(), 0);
    Ok(())
}

#[tokio::test]
async fn pending_survives_restart_without_retry() -> Result<(), Error> {
    let device = Fake::new("recovery");
    let journal = Journal::open(&device.path)?;
    assert!(Journal::open(&device.path).is_err());
    journal.reserve()?;
    drop(journal);
    let mut journal = Journal::open(&device.path)?;
    let result = Executor::default()
        .execute(
            &mut journal,
            &device,
            "test",
            Intent::Set(12),
            &CancellationToken::new(),
        )
        .await?;
    assert_eq!(result, UNKNOWN);
    assert_eq!(device.calls.get(), 0);
    assert!(!journal.recover()?);
    Ok(())
}

#[tokio::test]
async fn readback_drift_never_claims_success() -> Result<(), Error> {
    let mut device = Fake::new("drift");
    device.drift = true;
    let mut journal = Journal::open(&device.path)?;
    let result = Executor::default()
        .execute(
            &mut journal,
            &device,
            "test",
            Intent::Set(12),
            &CancellationToken::new(),
        )
        .await?;
    assert_eq!(result, UNKNOWN);
    assert_eq!(device.calls.get(), 1);
    Ok(())
}

#[tokio::test]
async fn journal_failure_and_cancellation_block_writes() -> Result<(), Error> {
    let device = Fake::new("blocked");
    let mut journal = Journal::open(&device.path)?;
    journal.db.execute_batch(
        "CREATE TRIGGER fail BEFORE INSERT ON operations BEGIN SELECT RAISE(ABORT,'full'); END;",
    )?;
    let cancel = CancellationToken::new();
    for _ in 0..2 {
        assert!(
            Executor::default()
                .execute(&mut journal, &device, "test", Intent::Set(12), &cancel)
                .await
                .is_err()
        );
        cancel.cancel();
    }
    assert_eq!(device.calls.get(), 0);
    Ok(())
}

#[test]
#[ignore = "isolated on-disk journal timing"]
fn full_sync_benchmark() -> Result<(), Error> {
    let device = Fake::new("bench");
    let journal = Journal::open(&device.path)?;
    let sync: u32 = journal
        .db
        .query_row("PRAGMA synchronous", [], |row| row.get(0))?;
    assert_eq!(sync, 2);
    let mut samples = Vec::new();
    for _ in 0..10000 {
        let start = Instant::now();
        let id = journal.reserve()?;
        journal.finish(&id, "verified")?;
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    eprintln!(
        "journal p50 {:?} p99 {:?}",
        samples.get(5000),
        samples.get(9900)
    );
    Ok(())
}

#[tokio::test]
#[ignore = "private PipeWire instance with a null sink only"]
async fn isolated_pipewire_readback() -> Result<(), Error> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").ok_or(Error::Unsafe)?;
    let expected = std::env::var_os("SUJA_TEST_RUNTIME").ok_or(Error::Unsafe)?;
    if runtime != expected || !std::path::Path::new(&runtime).starts_with("/tmp") {
        return Err(Error::Unsafe);
    }
    let device = desktop::Desktop;
    let original = device.snapshot().await?;
    if original.name != "suja_isolated_sink" {
        return Err(Error::Unsafe);
    }
    let mut target = original.clone();
    let mut samples = Vec::new();
    for percent in [15, 20, 25, 30, 35, 40, 45, 50, 55, 60] {
        let start = Instant::now();
        target.level = (percent * 65536 + 50) / 100;
        assert!(device.set(&target).await);
        let observed = device.snapshot().await?;
        assert_eq!(observed, target);
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    eprintln!(
        "null sink write and readback p50 {:?} max {:?}",
        samples.get(5),
        samples.last()
    );
    Ok(())
}

#[test]
fn crash_after_pending_commit_never_replays() -> Result<(), Error> {
    const CHILD: &str = "SUJA_VOLUME_CRASH_CHILD";
    if let Some(dir) = std::env::var_os(CHILD) {
        let journal = Journal::open(std::path::Path::new(&dir))?;
        journal.reserve()?;
        std::process::exit(72);
    }
    let device = Fake::new("abrupt");
    let status = std::process::Command::new(std::env::current_exe()?)
        .env(CHILD, &device.path)
        .args(["--exact", "tests::crash_after_pending_commit_never_replays"])
        .status()?;
    assert_eq!(status.code(), Some(72));
    let journal = Journal::open(&device.path)?;
    assert!(journal.recover()?);
    assert!(!journal.recover()?);
    let status: String = journal
        .db
        .query_row("SELECT status FROM operations", [], |row| row.get(0))?;
    assert_eq!(status, "unknown");
    assert_eq!(device.calls.get(), 0);
    Ok(())
}
