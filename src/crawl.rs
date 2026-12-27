use crate::{Page, Site};
use flate2::{Compression, write::GzEncoder};
use futures::{StreamExt, stream};
use reqwest::{
    Client, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    redirect::Policy,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufWriter, Write},
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

const BROWSER: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const AGENT: &str = "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko); compatible; ChatGPT-User/1.0; +https://openai.com/bot";
const HTML: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
const MARKDOWN: &str = "text/markdown, text/html;q=0.5, */*;q=0.1";
const MAX_BODY: usize = 4 * 1024 * 1024;

const FILES: [(&str, &str); 4] = [
    ("robots", "/robots.txt"),
    ("llms", "/llms.txt"),
    ("mcp", "/.well-known/mcp/server-card.json"),
    ("api_catalog", "/.well-known/api-catalog"),
];

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_multicast()
                || v.is_broadcast()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1])))
        }
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v4) => is_public(IpAddr::V4(v4)),
            None => v.segments()[0] & 0xe000 == 0x2000,
        },
    }
}

/// Чужой домен может указывать или редиректить в нашу локалку: туда не ходим.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            // Под нагрузкой резолвер теряет часть запросов, поэтому одна повторная попытка
            let mut found = tokio::net::lookup_host((name.as_str(), 0)).await;
            if found.is_err() {
                tokio::time::sleep(Duration::from_secs(1)).await;
                found = tokio::net::lookup_host((name.as_str(), 0)).await;
            }
            let addrs: Vec<SocketAddr> = found?.filter(|a| is_public(a.ip())).collect();
            if addrs.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

fn client() -> Client {
    Client::builder()
        .dns_resolver(Arc::new(PublicOnly))
        .redirect(Policy::custom(|a| {
            // IP-литералы идут мимо резолвера, поэтому отсекаем их здесь
            let host = a.url().host_str().unwrap_or("");
            let literal = host.starts_with('[') || host.parse::<IpAddr>().is_ok();
            if literal || a.previous().len() > 8 {
                a.stop()
            } else {
                a.follow()
            }
        }))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .pool_max_idle_per_host(1)
        .pool_idle_timeout(Duration::from_secs(5))
        .build()
        .expect("http client")
}

async fn try_get(c: &Client, url: &str, ua: &str, accept: &str) -> reqwest::Result<Page> {
    let mut r = c
        .get(url)
        .header("user-agent", ua)
        .header("accept", accept)
        .header("accept-language", "en-US,en;q=0.9")
        .send()
        .await?;
    let mut page = Page {
        status: r.status().as_u16(),
        url: r.url().to_string(),
        ctype: r
            .headers()
            .get("content-type")
            .map(|v| String::from_utf8_lossy(v.as_bytes()).to_lowercase())
            .unwrap_or_default(),
        ..Default::default()
    };
    let mut body = Vec::new();
    while let Some(chunk) = r.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_BODY {
            body.truncate(MAX_BODY);
            break;
        }
    }
    page.body = String::from_utf8_lossy(&body).into_owned();
    Ok(page)
}

async fn get(c: &Client, url: &str, ua: &str, accept: &str) -> Page {
    try_get(c, url, ua, accept).await.unwrap_or_else(|e| Page {
        url: url.into(),
        error: Some(format!("{e:?}").chars().take(300).collect()),
        ..Default::default()
    })
}

async fn site(c: &Client, stratum: String, domain: String) -> Site {
    let mut pages = BTreeMap::new();
    let mut start = String::new();
    let mut first = Page::default();
    for prefix in ["https://", "https://www.", "http://"] {
        start = format!("{prefix}{domain}/");
        first = get(c, &start, BROWSER, HTML).await;
        if first.error.is_none() {
            break;
        }
    }
    let base = Url::parse(&first.url).ok().filter(|_| first.ok());
    pages.insert("browser".into(), first);

    if let Some(base) = base {
        // Главная: строго по очереди, чтобы не ловить rate limit вместо диффа
        for (key, ua, accept) in [
            ("agent", AGENT, HTML),
            ("markdown", BROWSER, MARKDOWN),
            ("control", BROWSER, HTML),
        ] {
            pages.insert(key.into(), get(c, &start, ua, accept).await);
        }
        for (key, path) in FILES {
            let url = base.join(path).expect("static path");
            pages.insert(key.into(), get(c, url.as_str(), BROWSER, "*/*").await);
        }
    }
    Site {
        stratum,
        domain,
        pages,
    }
}

pub async fn run(input: &str, output: &str, concurrency: usize) {
    let list = std::fs::read_to_string(input).expect("read domains");
    let jobs: Vec<(String, String)> = list
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(s, d)| (s.into(), d.into()))
        .collect();
    let total = jobs.len();
    let c = client();
    let file = BufWriter::new(File::create(output).expect("create output"));
    let mut out = GzEncoder::new(file, Compression::fast());
    let mut results = stream::iter(jobs)
        .map(|(s, d)| {
            let c = c.clone();
            async move { site(&c, s, d).await }
        })
        .buffer_unordered(concurrency);
    let mut done = 0;
    while let Some(s) = results.next().await {
        serde_json::to_writer(&mut out, &s).expect("write");
        out.write_all(b"\n").expect("write");
        done += 1;
        if done % 500 == 0 || done == total {
            eprintln!("{done}/{total}");
        }
    }
    out.finish().expect("finish gzip").flush().expect("flush");
}
