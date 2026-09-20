//! Measure stored-name validation; fixtures and destruction are not timed.
#[path = "support/allocations.rs"]
mod allocations;
use nominal::{Preparation, Renamer};
use std::{fs, hint::black_box, path::PathBuf, time::Instant};

struct Fixture {
    _dir: tempfile::TempDir,
    pairs: Vec<(PathBuf, PathBuf)>,
}
impl Fixture {
    fn new(count: usize, dispersed: bool, unrelated: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("in")).unwrap();
        fs::create_dir(root.join("links")).unwrap();
        fs::create_dir(root.join("out")).unwrap();
        for i in 0..unrelated {
            fs::write(root.join("in").join(format!("unrelated-{i:06}")), []).unwrap();
        }
        let mut pairs = Vec::with_capacity(count);
        for i in 0..count {
            let parent = if dispersed {
                let p = root.join("in").join(format!("folder-{i:06}"));
                fs::create_dir(&p).unwrap();
                p
            } else {
                root.join("in")
            };
            let source = parent.join(format!("source-{i:06}.jpg"));
            fs::write(&source, []).unwrap();
            fs::hard_link(&source, root.join("links").join(format!("link-{i:06}"))).unwrap();
            pairs.push((source, root.join("out").join(format!("target-{i:06}.jpg"))));
        }
        Self { _dir: dir, pairs }
    }
    fn renamer(&self) -> Renamer<&PathBuf, &PathBuf> {
        Renamer::from_iter(self.pairs.iter().map(|(s, t)| (s, t)))
    }
    fn check(&self, preparation: Preparation<&PathBuf, &PathBuf>) {
        assert!(preparation.rejections().is_empty());
        assert_eq!(preparation.into_plan().unwrap().len(), self.pairs.len());
    }
}
fn measure(count: usize, dispersed: bool, unrelated: usize, count_allocations: bool) {
    let fixture = Fixture::new(count, dispersed, unrelated);
    let mut samples = Vec::new();
    for run in 0..8 {
        let renamer = fixture.renamer();
        let start = Instant::now();
        let preparation = black_box(renamer).prepare();
        let elapsed = start.elapsed();
        fixture.check(preparation);
        if run > 0 {
            samples.push(elapsed.as_secs_f64() * 1000.0);
        }
    }
    samples.sort_by(f64::total_cmp);
    let kind = if unrelated > 0 {
        "hardlinks/crowded-100k"
    } else if dispersed {
        "hardlinks/dispersed"
    } else {
        "hardlinks/shared"
    };
    print!(
        "{count:5} ops, {kind:28}: median {median:8.4} ms (min {min:.4}, max {max:.4})",
        median = samples[3],
        min = samples[0],
        max = samples[6]
    );
    if count_allocations {
        let renamer = fixture.renamer();
        let (preparation, counts) = allocations::measure(|| black_box(renamer).prepare());
        fixture.check(preparation);
        print!(
            ", {} alloc/realloc calls, {} requested bytes",
            counts.calls, counts.bytes
        );
    }
    println!();
}
fn main() {
    let count_allocations = std::env::var_os("NOMINAL_BENCH_ALLOCATIONS").is_some();
    for count in [1_000, 10_000] {
        measure(count, false, 0, count_allocations);
        measure(count, true, 0, count_allocations);
    }
    measure(1, false, 100_000, count_allocations);
}
