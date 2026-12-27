//! agentnet crawl <domains.tsv> <out.jsonl.gz> [concurrency]
//! agentnet classify <out.jsonl.gz> <sites.jsonl>
mod classify;
mod crawl;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize, Default)]
pub struct Page {
    pub status: u16,
    pub url: String,
    pub ctype: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Page {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Site {
    pub stratum: String,
    pub domain: String,
    pub pages: BTreeMap<String, Page>,
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["crawl", input, output] => crawl::run(input, output, 300).await,
        ["crawl", input, output, n] => {
            crawl::run(input, output, n.parse().expect("concurrency")).await
        }
        ["classify", input, output] => classify::run(input, output),
        _ => {
            eprintln!(
                "agentnet crawl <domains.tsv> <out.jsonl.gz> [concurrency]\nagentnet classify <out.jsonl.gz> <sites.jsonl>"
            );
            std::process::exit(2);
        }
    }
}
