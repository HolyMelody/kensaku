//! One-off diagnostic: histogram of `content_raw` stored sizes in an index.
//! Usage: cargo run --example index_stats -- <index-dir>

use tantivy::schema::{TantivyDocument, Value};
use tantivy::Index;

fn main() {
    let dir = std::env::args().nth(1).expect("index dir");
    let index = Index::open_in_dir(&dir).unwrap();
    let schema = index.schema();
    let raw = schema.get_field("content_raw").unwrap();
    let path = schema.get_field("path").unwrap();
    let reader = index.reader().unwrap();
    let searcher = reader.searcher();
    let mut sizes: Vec<(usize, String)> = Vec::new();
    let mut total_raw: usize = 0;
    let mut total_path: usize = 0;
    let field_names: Vec<String> = schema.fields().map(|(f, e)| format!("{:?}", e.name())).collect();
    let mut per_field: std::collections::HashMap<String, (u64, usize)> = std::collections::HashMap::new();
    for seg in searcher.segment_readers() {
        let store = seg.get_store_reader(10).unwrap();
        let alive = seg.alive_bitset();
        for doc in store.iter::<TantivyDocument>(alive) {
            let doc = doc.unwrap();
            let text = doc.get_first(raw).and_then(|v| v.as_str()).unwrap_or("");
            let p = doc.get_first(path).and_then(|v| v.as_str()).unwrap_or("");
            total_raw += text.len();
            total_path += p.len();
            sizes.push((text.len(), p.to_string()));
            for (field, value) in doc.field_values() {
                let name = format!("{:?}", field_names.get(field.field_id() as usize).unwrap_or(&String::new()));
                let e = per_field.entry(name).or_default();
                e.0 += 1;
                if let Some(s) = value.as_str() {
                    e.1 += s.len();
                }
            }
        }
    }
    println!("docs fields: {:?}", per_field);
    sizes.sort_by(|a, b| b.0.cmp(&a.0));
    let n = sizes.len();
    let sum: usize = sizes.iter().map(|(s, _)| *s).sum();
    println!("docs={} total_raw={} MiB ({:.1} KiB/doc) total_path={} MiB", n, sum / (1024 * 1024), sum as f64 / 1024.0 / n.max(1) as f64, total_path / (1024 * 1024));
    let pct = |p: f64| sizes[(n as f64 * p) as usize].0;
    println!("p50={} KiB p90={} KiB p99={} KiB p99.9={} KiB max={} KiB", pct(0.5) / 1024, pct(0.9) / 1024, pct(0.99) / 1024, pct(0.999) / 1024, sizes.first().map(|x| x.0).unwrap_or(0) / 1024);
    for (limit, label) in [(1 << 20, ">=1MiB"), (256 << 10, ">=256KiB"), (64 << 10, ">=64KiB"), (16 << 10, ">=16KiB")] {
        let c = sizes.iter().filter(|(s, _)| *s >= limit).count();
        let bytes: usize = sizes.iter().filter(|(s, _)| *s >= limit).map(|(s, _)| *s).sum();
        println!("{}: {} docs, {} MiB", label, c, bytes / (1024 * 1024));
    }
    println!("top 25:");
    for (s, p) in sizes.iter().take(25) {
        println!("  {} KiB  {}", s / 1024, p);
    }
}