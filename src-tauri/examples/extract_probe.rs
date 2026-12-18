//! One-off diagnostic for the "pending after extraction timeout" report.
//!
//! Reads a file list (one path per line) and, for each file, measures
//!   * the raw extraction cost with no timeout (`extract_pdf` for PDFs), and
//!   * the production path (`extract_document_checked`, which runs on the
//!     extraction pool under the per-file timeout),
//! so a timeout can be attributed to the document itself instead of guessed at.
//!
//! Usage: cargo run --example extract_probe -- <path-list.txt> [max_file_mb] [max_text_bytes]

use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let list = args.get(1).expect("path list");
    let max_file_mb: u64 = args.get(2).and_then(|v| v.parse().ok()).unwrap_or(50);
    let max_text: usize = args.get(3).and_then(|v| v.parse().ok()).unwrap_or(4_000_000);

    // Mirror the app configuration so the caps match the reported crawl.
    kensaku_lib::indexer::extract::set_content_caps(max_file_mb, max_text, 200);

    let body = std::fs::read_to_string(list).expect("read list");
    let paths: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    println!(
        "path\tsize_mib\tpages\traw_ms\ttext_bytes\tscanned\tencrypted\tprod_ms\tprod_ok\tprod_retry"
    );

    let mut raw_total_ms = 0u128;
    let mut prod_timeouts = 0usize;
    let mut raw_slow = 0usize;

    let total_paths = paths.len();
    for raw in &paths {
        let path = Path::new(raw);
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let mut pages = 0usize;
        let mut text_bytes = 0usize;
        let mut scanned = false;
        let mut encrypted = false;
        let started = Instant::now();
        if ext == "pdf" {
            if let Some(res) = kensaku_lib::indexer::extract::pdf::extract_pdf(path, max_text) {
                pages = res.page_count;
                text_bytes = res.text.len();
                scanned = res.is_scanned;
                encrypted = res.is_encrypted;
            }
        } else {
            if let Some(doc) = kensaku_lib::indexer::extract::extract_document(path, max_text as u64) {
                pages = doc.page_count.unwrap_or(0);
                text_bytes = doc.text.len();
                scanned = doc.is_scanned;
                encrypted = doc.is_encrypted;
            }
        }
        let raw_ms = started.elapsed().as_millis();
        raw_total_ms += raw_ms;
        if raw_ms > 40_000 {
            raw_slow += 1;
        }

        let started = Instant::now();
        let (doc, retry) =
            kensaku_lib::indexer::extract::extract_document_checked(path, max_text as u64);
        let prod_ms = started.elapsed().as_millis();
        if retry {
            prod_timeouts += 1;
        }
        println!(
            "{}\t{:.1}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            path.display(),
            size as f64 / 1_048_576.0,
            pages,
            raw_ms,
            text_bytes,
            scanned,
            encrypted,
            prod_ms,
            doc.is_some(),
            retry
        );
    }

    println!(
        "# files={} raw_total_s={:.1} raw_over_40s={} prod_retry={}",
        total_paths,
        raw_total_ms as f64 / 1000.0,
        raw_slow,
        prod_timeouts
    );
}