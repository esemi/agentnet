use crate::{Page, Site};
use flate2::read::MultiGzDecoder;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};

/// Боты, которые ходят по запросу человека. Блокировка краулеров для обучения уровнем 0 не считается.
const USER_AGENTS: [&str; 4] = [
    "chatgpt-user",
    "claude-user",
    "perplexity-user",
    "claude-web",
];
const TRAINING: [&str; 5] = [
    "gptbot",
    "claudebot",
    "ccbot",
    "google-extended",
    "bytespider",
];

/// Порог подобран на пилоте: у отдельных текстов для агентов совпадение до 15%,
/// у автоконвертации HTML от 25%.
const REWRITTEN: f64 = 0.2;

#[derive(Serialize, Default)]
struct Verdict {
    stratum: String,
    domain: String,
    /// None: сайт не ответил 2xx даже браузеру или домен припаркован.
    /// 3 означает кандидата: такие сайты проверяем глазами.
    level: Option<u8>,
    signals: Vec<&'static str>,
    text_browser: usize,
    text_control: usize,
    text_agent: usize,
    text_markdown: usize,
    markdown_overlap: Option<f64>,
    /// Куда привели редиректы: по нему видны зеркала и дубли
    url: String,
}

/// Видимый текст: без тегов, script/style и лишних пробелов.
pub fn text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut i = 0;
    while i < html.len() {
        let Some(lt) = lower[i..].find('<').map(|p| p + i) else {
            out.push_str(&html[i..]);
            break;
        };
        out.push_str(&html[i..lt]);
        out.push(' ');
        let rest = &lower[lt..];
        let close = ["script", "style", "noscript", "template", "svg"]
            .iter()
            .find(|t| {
                rest[1..].starts_with(**t)
                    && !rest[1 + t.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
            })
            .map(|t| format!("</{t}"));
        let from = if rest.starts_with("<!--") {
            rest.find("-->").map(|p| lt + p + 2)
        } else if let Some(close) = close {
            rest.find(&close).map(|p| lt + p)
        } else {
            Some(lt)
        };
        i = match from.and_then(|f| lower[f..].find('>').map(|p| f + p + 1)) {
            Some(next) => next,
            None => break,
        };
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn looks_html(p: &Page) -> bool {
    let head: String = p
        .body
        .trim_start()
        .chars()
        .take(300)
        .collect::<String>()
        .to_lowercase();
    p.ctype.contains("html")
        || head.contains("<!doctype")
        || head.contains("<html")
        || head.contains("<head")
}

/// Есть ли для бота собственная группа с `Disallow: /`.
pub fn robots_blocks(robots: &str, bots: &[&str]) -> bool {
    let (mut matched, mut in_rules) = (false, false);
    for line in robots.lines() {
        let line = line.split('#').next().unwrap_or("").trim().to_lowercase();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if key.trim() == "user-agent" {
            if in_rules {
                (matched, in_rules) = (false, false);
            }
            matched |= bots.contains(&value);
        } else {
            in_rules = true;
            if matched && key.trim() == "disallow" && value == "/" {
                return true;
            }
        }
    }
    false
}

fn is_llms_txt(p: &Page) -> bool {
    p.ok()
        && !looks_html(p)
        && p.body
            .lines()
            .any(|l| l.trim_start_matches('\u{feff}').starts_with("# "))
}

fn is_parked(p: &Page) -> bool {
    let body = p.body.to_lowercase();
    [
        "href=\"/lander\"",
        "sedoparking",
        "parkingcrew",
        "domain is for sale",
        "buy this domain",
        "hugedomains.com",
    ]
    .iter()
    .any(|m| body.contains(m))
}

/// Markdown без адресов ссылок: иначе URL раздувают длину текста.
fn markdown_text(md: &str) -> String {
    let mut parts = md.split("](");
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        out.push(' ');
        out.push_str(part.split_once(')').map_or("", |(_, rest)| rest));
    }
    text(&out)
}

/// Доля фраз `a` по 4 слова, которые дословно есть в `b`. По отдельным словам сравнивать
/// нельзя: на большой странице найдётся почти любое.
fn overlap(a: &str, b: &str) -> f64 {
    let phrases = |s: &str| -> HashSet<String> {
        let s = s.to_lowercase();
        let words: Vec<&str> = s
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        words.windows(4).map(|w| w.join(" ")).collect()
    };
    let (a, b) = (phrases(a), phrases(b));
    a.intersection(&b).count() as f64 / a.len().max(1) as f64
}

fn json(p: &Page) -> Option<serde_json::Value> {
    p.ok()
        .then(|| serde_json::from_str(p.body.trim_start_matches('\u{feff}')).ok())?
}

fn verdict(site: Site) -> Verdict {
    let none = Page::default();
    let page = |k: &str| site.pages.get(k).unwrap_or(&none);
    let (browser, control, agent, md) = (
        page("browser"),
        page("control"),
        page("agent"),
        page("markdown"),
    );
    let len = |p: &Page| {
        if p.ok() {
            text(&p.body).chars().count()
        } else {
            0
        }
    };
    let mut v = Verdict {
        text_browser: len(browser),
        text_control: len(control),
        text_agent: len(agent),
        text_markdown: if md.ok() {
            markdown_text(&md.body).chars().count()
        } else {
            0
        },
        ..Default::default()
    };
    if browser.ok() && is_parked(browser) {
        v.signals.push("parked");
    } else if browser.ok() {
        let mut s = Vec::new();
        let robots = page("robots");
        let robots_txt = if robots.ok() && !looks_html(robots) {
            robots.body.as_str()
        } else {
            ""
        };

        // Уровень 0 ставим только по robots.txt. HTTP-отказ значит лишь, что отбили наш
        // поддельный User-Agent: настоящего агента по IP могли бы и пустить.
        if robots_blocks(robots_txt, &USER_AGENTS) {
            s.push("robots_blocks_agent");
        }
        let blocks = !s.is_empty();
        if robots_blocks(robots_txt, &TRAINING) {
            s.push("robots_blocks_training");
        }
        if control.ok() && matches!(agent.status, 401 | 402 | 403 | 406 | 429 | 451) {
            s.push("http_rejects_fake_agent");
        }

        // Уровень 2
        let before = s.len();
        if is_llms_txt(page("llms")) {
            s.push("llms_txt");
        }
        let has_md = md.ok()
            && md.ctype.contains("text/markdown")
            && !looks_html(md)
            && !md.body.trim().is_empty();
        if has_md {
            s.push("markdown");
        }
        if json(page("mcp")).is_some_and(|j| {
            ["name", "serverInfo", "transport", "remotes", "tools"]
                .iter()
                .any(|k| j.get(k).is_some())
        }) {
            s.push("mcp_card");
        }
        if json(page("api_catalog")).is_some_and(|j| j.get("linkset").is_some()) {
            s.push("api_catalog");
        }
        if browser.body.contains("navigator.modelContext")
            || browser.body.contains("document.modelContext")
        {
            s.push("webmcp");
        }

        // Два браузерных ответа должны совпасть с точностью до 10%, иначе сравнивать нечего
        let human = v.text_browser.max(v.text_control);
        let stable = control.ok() && v.text_browser.abs_diff(v.text_control) * 10 <= human;
        let more = |n: usize| stable && n > human * 3 / 2 && n > human + 500;
        // Обычно это prerender: человек увидит то же самое после выполнения JS
        if more(v.text_agent) {
            s.push("agent_gets_more");
        }
        let supports = s.len() > before;

        // Уровень 3: для агента написан отдельный текст. На JS-приложениях не проверяем,
        // там текста в HTML почти нет и сравнивать не с чем.
        let mut first = false;
        if has_md && stable && human >= 500 {
            if more(v.text_markdown) {
                s.push("markdown_gets_more");
            }
            let share = overlap(&markdown_text(&md.body), &text(&browser.body));
            v.markdown_overlap = Some(share);
            if v.text_markdown >= 200 && share < REWRITTEN {
                s.push("markdown_rewritten");
                first = true;
            }
        }
        v.level = Some(match (first, blocks, supports) {
            (true, _, _) => 3,
            (_, true, _) => 0,
            (_, _, true) => 2,
            _ => 1,
        });
        v.signals = s;
    }
    v.url = browser.url.clone();
    v.stratum = site.stratum;
    v.domain = site.domain;
    v
}

pub fn run(input: &str, output: &str) {
    let reader = BufReader::new(MultiGzDecoder::new(File::open(input).expect("open input")));
    let mut out = BufWriter::new(File::create(output).expect("create output"));
    let mut stats: BTreeMap<String, (usize, usize, BTreeMap<String, usize>)> = BTreeMap::new();
    for line in reader.lines() {
        let v = verdict(serde_json::from_str(&line.expect("read")).expect("parse"));
        let (total, alive, counts) = stats.entry(v.stratum.clone()).or_default();
        *total += 1;
        if let Some(level) = v.level {
            *alive += 1;
            *counts.entry(format!("level {level}")).or_default() += 1;
            for s in &v.signals {
                *counts.entry(format!("  {s}")).or_default() += 1;
            }
        }
        serde_json::to_writer(&mut out, &v).expect("write");
        out.write_all(b"\n").expect("write");
    }
    out.flush().expect("flush");
    for (stratum, (total, alive, counts)) in stats {
        println!("\n{stratum}: {alive} live sites of {total}");
        for (k, n) in counts {
            println!("{k:<26}{n:>6}{:>8.2}%", 100.0 * n as f64 / alive as f64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_markup() {
        let html = "<head><style>a{}</style></head><p>Привет <b>мир</b><!-- x > y --><script>if(1<2){}</script> !";
        assert_eq!(text(html), "Привет мир !");
        assert_eq!(text("<header>a</header><p>b"), "a b");
        assert_eq!(text("a <script>never closed"), "a");
    }

    #[test]
    fn robots_groups() {
        let r = "User-agent: GPTBot\nUser-agent: ChatGPT-User\nDisallow: / # no\n\nUser-agent: *\nDisallow: /admin";
        assert!(robots_blocks(r, &USER_AGENTS));
        assert!(!robots_blocks(r, &["claudebot"]));
        assert!(!robots_blocks(
            "User-agent: ChatGPT-User\nDisallow:\nUser-agent: *\nDisallow: /",
            &USER_AGENTS
        ));
    }

    fn site(pages: &[(&str, u16, &str, &str)]) -> Site {
        let pages = pages
            .iter()
            .map(|(k, status, ctype, body)| {
                let p = Page {
                    status: *status,
                    ctype: (*ctype).into(),
                    body: (*body).into(),
                    ..Default::default()
                };
                (k.to_string(), p)
            })
            .collect();
        Site {
            stratum: "t".into(),
            domain: "d".into(),
            pages,
        }
    }

    #[test]
    fn levels() {
        let long = "word ".repeat(400);
        let h = "text/html";
        let base = [
            ("browser", 200, h, long.as_str()),
            ("control", 200, h, long.as_str()),
        ];
        let with = |extra: &[(&'static str, u16, &'static str, &str)]| {
            let mut p: Vec<(&str, u16, &str, &str)> = base.to_vec();
            p.extend_from_slice(extra);
            verdict(site(&p)).level
        };
        assert_eq!(verdict(site(&[("browser", 403, h, "")])).level, None);
        assert_eq!(with(&[("agent", 200, h, &long)]), Some(1));
        assert_eq!(with(&[("agent", 403, h, "")]), Some(1));
        assert_eq!(
            with(&[(
                "robots",
                200,
                "text/plain",
                "User-agent: Claude-User\nDisallow: /"
            )]),
            Some(0)
        );
        let md = "text/markdown";
        assert_eq!(with(&[("markdown", 200, md, "# Hi\n\nword word")]), Some(2));
        assert_eq!(
            with(&[("markdown", 200, md, "<!doctype html><p>word")]),
            Some(1)
        );
        let agents_only = format!(
            "# Agents {}",
            "connect through our dedicated server endpoint ".repeat(8)
        );
        assert_eq!(with(&[("markdown", 200, md, &agents_only)]), Some(3));
        let spa = [
            ("browser", 200, h, "<script src=a></script>"),
            ("control", 200, h, ""),
            ("llms", 200, "text/plain", "# Site"),
        ];
        assert_eq!(verdict(site(&spa)).level, Some(2));
        assert_eq!(
            verdict(site(&[("browser", 200, h, "This domain is for sale")])).level,
            None
        );
        assert_eq!(with(&[("llms", 200, "text/plain", "# Site")]), Some(2));
        assert_eq!(with(&[("llms", 200, h, "<!doctype html># Site")]), Some(1));
        assert_eq!(with(&[("agent", 200, h, &long.repeat(3))]), Some(2));
    }
}
