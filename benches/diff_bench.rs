#![allow(clippy::expect_used)]

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use specquake::diff;
use specquake::parser::parse_file;
use std::path::PathBuf;

fn bench_compare(c: &mut Criterion) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let old = root.join("examples/specs/petstore-v1.yaml");
    let new = root.join("examples/specs/petstore-v2.yaml");

    c.bench_function("compare_petstore", |b| {
        b.iter(|| {
            let old_spec = parse_file(&old).expect("old spec");
            let new_spec = parse_file(&new).expect("new spec");
            black_box(diff::compare(&old_spec, &new_spec).expect("compare"));
        });
    });
}

criterion_group!(benches, bench_compare);
criterion_main!(benches);
