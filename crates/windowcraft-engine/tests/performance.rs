// Made by Nordan
//! Engine timings for comparing two versions on the same computer.
//!
//! `cargo test --release --locked -p windowcraft-engine --test performance -- --ignored --nocapture`
//!
//! The file uses only public API that 2.2.5 has too, so copy it there unchanged.
//! All writes stay in a temporary folder, an in-memory service table and
//! `HKCU\Software\WindowCraft_TestSandbox`. Tweaks with native steps are left out.
//!
//! In rows marked "disk" redb flushes every commit, so they measure the drive too.

use std::sync::Arc;
use std::time::{Duration, Instant};
use windowcraft_config::localize::text_for;
use windowcraft_config::{Catalog, StartupType, Tweak, TweakKind};
use windowcraft_engine::cleaner::scan_dir;
use windowcraft_engine::services::MemoryServices;
use windowcraft_engine::snapshot::Change;
use windowcraft_engine::testing::Sandbox;
use windowcraft_engine::{
    CancelToken, Detection, Engine, RecordingRunner, RegPath, RegValue, SessionState, SnapshotStore, TweakAction,
};

const WARM_UP: usize = 5;
const READS: usize = 60;
const WRITES: usize = 30;
const OLD_SESSIONS: usize = 200;

struct Row {
    label: &'static str,
    samples: Vec<Duration>,
}

impl Row {
    fn new(label: &'static str) -> Self {
        Self { label, samples: Vec::new() }
    }

    /// Times `work` alone. The caller checks and drops the result off the clock.
    fn time<T>(&mut self, work: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let value = work();
        self.samples.push(start.elapsed());
        value
    }

    fn print(mut self) {
        self.samples.drain(..WARM_UP);
        self.samples.sort();
        let count = self.samples.len();
        let rank = |percent: usize| self.samples[(count * percent).div_ceil(100) - 1].as_secs_f64() * 1000.0;
        println!("{:<40} {:>9.3} ms median {:>9.3} ms p95, n={count}", self.label, rank(50), rank(95));
    }
}

fn same(a: &Catalog, b: &Catalog) -> bool {
    a.apps == b.apps && a.tweaks == b.tweaks && a.features == b.features && a.appx == b.appx && a.english == b.english
}

/// The start in another language needs both catalogs. 2.2.5 parsed the English
/// one twice, 2.2.6 clones it. Compare each version by its own start row.
fn catalogs() {
    let mut single = Row::new("catalog, English");
    let mut parse_twice = Row::new("catalog, Polish start as in 2.2.5");
    let mut parse_once = Row::new("catalog, Polish start as in 2.2.6");
    for _ in 0..WARM_UP + READS {
        let expected = single.time(|| Catalog::load().unwrap());
        let (polish, english) = parse_twice.time(|| (Catalog::load_in("pl").unwrap(), Catalog::load().unwrap()));
        let (translated, original) = parse_once.time(|| {
            let english = Catalog::load().unwrap();
            let mut polish = english.clone();
            polish.apply(&text_for("pl").unwrap().unwrap());
            (polish, english)
        });
        assert!(same(&expected, &english) && same(&expected, &original) && same(&polish, &translated));
        assert!(expected.english.is_empty() && !polish.english.is_empty());
    }
    single.print();
    parse_twice.print();
    parse_once.print();
}

fn add_old_sessions(store: &SnapshotStore) {
    for _ in 0..OLD_SESSIONS {
        let id = store.begin_session("Earlier session").unwrap();
        let changes: Vec<_> = (0..10)
            .map(|index| Change::Registry {
                path: format!(r"HKCU\Software\Earlier\{id}"),
                name: format!("Value{index}"),
                before: None,
                after: Some(RegValue::DWord(index)),
                key: None,
            })
            .collect();
        store.record(id, "activity", &changes).unwrap();
        store.finish_session(id, SessionState::Committed).unwrap();
    }
}

fn time_machine() {
    let sandbox = Sandbox::new("performance");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.redb");
    let catalog = Arc::new(Catalog::load().unwrap());
    let rules = catalog.tweaks.iter().flat_map(|tweak| &tweak.services);
    let table: Vec<(&str, StartupType)> = rules.map(|rule| (rule.name.as_str(), rule.original)).collect();
    let services = Arc::new(MemoryServices::with(&table));
    let engine = Engine {
        scope: sandbox.scope.clone(),
        services: services.clone(),
        native: Arc::new(RecordingRunner::default()),
        store: Arc::new(SnapshotStore::open(&path).unwrap()),
        catalog: catalog.clone(),
        ram_kb: 16 * 1024 * 1024,
        os_build: "26300.1000".to_owned(),
    };
    add_old_sessions(&engine.store);

    let tweaks: Vec<&Tweak> = catalog
        .tweaks
        .iter()
        .filter(|t| t.is_detectable() && t.prepare.is_empty() && t.apply.is_empty() && t.undo.is_empty())
        .collect();
    let batch: Vec<(&Tweak, TweakAction)> = tweaks
        .iter()
        .map(|&tweak| {
            let action = match tweak.kind {
                TweakKind::Toggle => TweakAction::Set(true),
                TweakKind::Segmented => TweakAction::Select(tweak.options[1].value().to_owned()),
                _ => TweakAction::Apply,
            };
            (tweak, action)
        })
        .collect();
    let targets: usize = tweaks.iter().map(|tweak| tweak.registry.len() + tweak.services.len()).sum();
    println!("{} tweaks, {targets} targets, {OLD_SESSIONS} earlier sessions", tweaks.len());

    let apply = || {
        let report = engine.run("Benchmark", &batch, &CancelToken::new(), |_, _| {}).unwrap();
        assert!(report.failed.is_empty() && report.applied.len() == batch.len(), "{:?}", report.failed);
        report.session
    };
    let all_applied = || tweaks.iter().all(|tweak| engine.detect(tweak).unwrap() == Detection::Applied);
    let assert_original = || {
        for tweak in &tweaks {
            for entry in &tweak.registry {
                let path = RegPath::parse(&entry.path).unwrap();
                assert_eq!(sandbox.scope.read(&path, &entry.name).unwrap(), None, "{}", tweak.id);
            }
            for rule in &tweak.services {
                assert_eq!(services.startup(&rule.name), Some(rule.original), "{}", rule.name);
            }
        }
    };

    let mut applying = Row::new("apply all in one session, disk");
    let mut undo_one = Row::new("undo one change of that session, disk");
    let mut undo_rest = Row::new("roll back that session, disk");
    for _ in 0..WARM_UP + WRITES {
        let session = applying.time(apply);
        assert!(all_applied());
        let records = engine.store.changes(session).unwrap();
        assert_eq!(records.len(), targets);
        let last = records[targets - 1].index;
        undo_one.time(|| engine.rollback_change(session, last).unwrap());
        let undone = engine.store.changes(session).unwrap().into_iter().filter(|record| record.rolled_back);
        assert_eq!(undone.map(|record| record.index).collect::<Vec<_>>(), [last]);
        undo_rest.time(|| engine.rollback_session(session).unwrap());
        assert_eq!(engine.store.session(session).unwrap().unwrap().state, SessionState::RolledBack);
        assert!(engine.store.applied().unwrap().is_empty());
        assert_original();
    }

    let session = apply();
    let total = OLD_SESSIONS + WARM_UP + WRITES + 1;
    let mut detect = Row::new("detect every applied tweak");
    let mut page = Row::new("Time Machine page, sessions and drift");
    let mut changes = Row::new("changes of the largest session");
    for _ in 0..WARM_UP + READS {
        assert!(detect.time(all_applied));
        let (sessions, drift) = page.time(|| (engine.store.sessions().unwrap(), engine.detect_drift().unwrap()));
        assert_eq!((sessions.len(), sessions[0].id), (total, session));
        assert!(drift.is_empty(), "{drift:?}");
        assert_eq!(changes.time(|| engine.store.changes(session).unwrap()).len(), targets);
    }

    // The database allows one owner, so the engine has to let go of it first.
    drop(engine);
    let mut open = Row::new("open the existing history");
    for _ in 0..WARM_UP + READS {
        let store = open.time(|| SnapshotStore::open(&path).unwrap());
        assert_eq!(store.sessions().unwrap().len(), total);
    }

    for row in [open, page, changes, detect, applying, undo_one, undo_rest] {
        row.print();
    }
}

fn scan() {
    let dir = tempfile::tempdir().unwrap();
    for folder in 0..20 {
        let folder = dir.path().join(folder.to_string());
        std::fs::create_dir(&folder).unwrap();
        for file in 0..200 {
            std::fs::write(folder.join(file.to_string()), [0; 128]).unwrap();
        }
    }
    let mut row = Row::new("scan 4000 files in 20 folders, warm");
    for _ in 0..WARM_UP + READS {
        let size = row.time(|| scan_dir(dir.path()));
        assert_eq!((size.files, size.bytes), (4000, 4000 * 128));
    }
    row.print();
}

/// One test, so the parts never run at the same time.
#[test]
#[ignore = "benchmark, needs --release and an idle computer"]
fn engine_timings() {
    if cfg!(debug_assertions) {
        panic!("run with --release");
    }
    println!("engine {}", env!("CARGO_PKG_VERSION"));
    catalogs();
    time_machine();
    scan();
}
