use std::collections::HashSet;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

use crate::schema::{kinds, Event};
use crate::store::Store;

const MESSAGE_CAP: usize = 500;

/// A single failed test extracted from a runner report.
#[derive(Debug, Clone)]
pub struct TestFailure {
    /// Test name / node id.
    pub name: String,
    /// Failure message (truncated).
    pub message: String,
}

#[derive(Debug, Default)]
struct Parsed {
    runner: String,
    total: u32,
    failed: u32,
    skipped: u32,
    duration_ms: u64,
    failures: Vec<TestFailure>,
    passed_names: Vec<String>,
    flaky_reported: bool,
}

fn cap(s: &str) -> String {
    s.chars().take(MESSAGE_CAP).collect()
}

/// Ingest a JUnit XML, pytest JSON, or Playwright JSON report as a
/// `test_result` event, detecting flaky tests against prior runs this session.
pub fn ingest(store: &Store, path: &Path) -> Result<Event> {
    let raw =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let trimmed = raw.trim_start();
    let parsed = if trimmed.starts_with('<') {
        parse_junit(trimmed)?
    } else {
        let v: Value =
            serde_json::from_str(trimmed).context("test report is neither XML nor JSON")?;
        if v.get("suites").is_some() || v.get("stats").is_some() {
            parse_playwright(&v)
        } else if v.get("tests").is_some() && v.get("summary").is_some() {
            parse_pytest(&v)
        } else {
            bail!("unrecognized test report format (expected JUnit XML, pytest JSON, or Playwright JSON)")
        }
    };

    let prior = store.session_events()?;
    let prior_failed: HashSet<String> = prior
        .iter()
        .filter(|e| {
            e.kind == kinds::TEST_RESULT
                && e.data.get("runner").and_then(|r| r.as_str()) == Some(parsed.runner.as_str())
        })
        .filter_map(|e| e.data.get("failures").and_then(|f| f.as_array()))
        .flatten()
        .filter_map(|f| f.get("name").and_then(|n| n.as_str()).map(str::to_string))
        .collect();
    let flaky_tests: Vec<String> = parsed
        .passed_names
        .iter()
        .filter(|n| prior_failed.contains(*n))
        .cloned()
        .collect();
    let flaky = parsed.flaky_reported || !flaky_tests.is_empty();
    let passed = parsed
        .total
        .saturating_sub(parsed.failed)
        .saturating_sub(parsed.skipped);

    let mut data = json!({
        "runner": parsed.runner,
        "total": parsed.total,
        "passed": passed,
        "failed": parsed.failed,
        "skipped": parsed.skipped,
        "duration_ms": parsed.duration_ms,
        "flaky": flaky,
        "failures": parsed
            .failures
            .iter()
            .map(|f| json!({"name": f.name, "message": f.message}))
            .collect::<Vec<_>>(),
    });
    if !flaky_tests.is_empty() {
        data["flaky_tests"] = json!(flaky_tests);
    }
    let ev = Event::new(kinds::TEST_RESULT, "tests", data);
    store.append(&ev)?;
    Ok(ev)
}

fn attr_get(e: &quick_xml::events::BytesStart, key: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == key)
        .and_then(|a| a.unescape_value().ok())
        .map(|s| s.into_owned())
}

fn finalize_case(p: &mut Parsed, name: &str, failed: bool, skipped: bool, msgs: &[String]) {
    if failed {
        if msgs.is_empty() {
            p.failures.push(TestFailure {
                name: name.to_string(),
                message: String::new(),
            });
        } else {
            for m in msgs {
                p.failures.push(TestFailure {
                    name: name.to_string(),
                    message: cap(m),
                });
            }
        }
    } else if skipped {
        p.skipped += 1;
    } else {
        p.passed_names.push(name.to_string());
    }
}

fn parse_junit(xml: &str) -> Result<Parsed> {
    use quick_xml::events::Event as XmlEvent;
    use quick_xml::Reader;

    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut p = Parsed {
        runner: "junit".to_string(),
        ..Default::default()
    };
    let mut in_case = false;
    let mut case_name = String::new();
    let mut case_failed = false;
    let mut case_skipped = false;
    let mut case_msgs: Vec<String> = Vec::new();
    let mut in_failure = false;
    let mut current_msg = String::new();
    let mut time_secs = 0f64;
    let mut counted_total = 0u32;

    loop {
        let ev = match reader.read_event() {
            Ok(XmlEvent::Eof) => break,
            Ok(ev) => ev,
            Err(e) => bail!("JUnit XML parse error: {e}"),
        };
        match ev {
            XmlEvent::Start(e) => match e.name().as_ref() {
                b"testsuite" => {
                    if let Some(t) = attr_get(&e, b"time").and_then(|s| s.parse::<f64>().ok()) {
                        time_secs += t;
                    }
                }
                b"testcase" => {
                    counted_total += 1;
                    in_case = true;
                    case_failed = false;
                    case_skipped = false;
                    case_msgs.clear();
                    case_name = attr_get(&e, b"name").unwrap_or_default();
                }
                b"failure" | b"error" if in_case => {
                    case_failed = true;
                    in_failure = true;
                    current_msg = attr_get(&e, b"message").unwrap_or_default();
                }
                b"skipped" if in_case => {
                    case_skipped = true;
                }
                _ => {}
            },
            XmlEvent::Empty(e) => match e.name().as_ref() {
                b"testsuite" => {
                    if let Some(t) = attr_get(&e, b"time").and_then(|s| s.parse::<f64>().ok()) {
                        time_secs += t;
                    }
                }
                b"testcase" => {
                    counted_total += 1;
                    let name = attr_get(&e, b"name").unwrap_or_default();
                    finalize_case(&mut p, &name, false, false, &[]);
                }
                b"failure" | b"error" if in_case => {
                    case_failed = true;
                    case_msgs.push(attr_get(&e, b"message").unwrap_or_default());
                }
                b"skipped" if in_case => {
                    case_skipped = true;
                }
                _ => {}
            },
            XmlEvent::Text(t) => {
                if in_failure {
                    if let Ok(txt) = t.unescape() {
                        let txt = txt.trim();
                        if !txt.is_empty() {
                            if !current_msg.is_empty() {
                                current_msg.push(' ');
                            }
                            current_msg.push_str(txt);
                        }
                    }
                }
            }
            XmlEvent::End(e) => match e.name().as_ref() {
                b"failure" | b"error" if in_failure => {
                    case_msgs.push(std::mem::take(&mut current_msg));
                    in_failure = false;
                }
                b"testcase" if in_case => {
                    finalize_case(&mut p, &case_name, case_failed, case_skipped, &case_msgs);
                    in_case = false;
                }
                _ => {}
            },
            _ => {}
        }
    }

    p.total = counted_total;
    p.failed = p.failures.len() as u32;
    p.duration_ms = (time_secs * 1000.0) as u64;
    Ok(p)
}

fn parse_pytest(v: &Value) -> Parsed {
    let mut p = Parsed {
        runner: "pytest".to_string(),
        ..Default::default()
    };
    let summary = &v["summary"];
    p.total = summary["total"].as_u64().unwrap_or(0) as u32;
    p.failed = summary["failed"].as_u64().unwrap_or(0) as u32;
    p.skipped = summary["skipped"].as_u64().unwrap_or(0) as u32;
    p.duration_ms = (v["duration"].as_f64().unwrap_or(0.0) * 1000.0) as u64;
    if let Some(tests) = v["tests"].as_array() {
        if p.total == 0 {
            p.total = tests.len() as u32;
        }
        for t in tests {
            let nodeid = t["nodeid"].as_str().unwrap_or("").to_string();
            match t["outcome"].as_str().unwrap_or("") {
                "failed" => {
                    let msg = ["call", "setup", "teardown"]
                        .iter()
                        .find_map(|ph| t[*ph]["longrepr"].as_str())
                        .unwrap_or("failed")
                        .to_string();
                    p.failures.push(TestFailure {
                        name: nodeid,
                        message: cap(&msg),
                    });
                }
                "passed" => p.passed_names.push(nodeid),
                _ => {}
            }
        }
        if p.failed == 0 {
            p.failed = p.failures.len() as u32;
        }
    }
    p
}

fn walk_playwright(
    suites: &Value,
    prefix: &str,
    p: &mut Parsed,
    total: &mut u32,
    failed: &mut u32,
) {
    if let Some(arr) = suites.as_array() {
        for s in arr {
            let title = s["title"].as_str().unwrap_or("");
            let path = if prefix.is_empty() {
                title.to_string()
            } else {
                format!("{prefix} › {title}")
            };
            if let Some(specs) = s["specs"].as_array() {
                for spec in specs {
                    *total += 1;
                    let name = format!("{} › {}", path, spec["title"].as_str().unwrap_or(""));
                    let ok = spec["ok"].as_bool().unwrap_or(true);
                    if !ok {
                        *failed += 1;
                        let msg = spec["tests"]
                            .as_array()
                            .and_then(|ts| ts.first())
                            .and_then(|t| t["results"].as_array())
                            .and_then(|rs| rs.last())
                            .and_then(|r| r["error"]["message"].as_str())
                            .unwrap_or("failed")
                            .to_string();
                        p.failures.push(TestFailure {
                            name: name.clone(),
                            message: cap(&msg),
                        });
                    } else {
                        p.passed_names.push(name);
                    }
                }
            }
            walk_playwright(&s["suites"], &path, p, total, failed);
        }
    }
}

fn parse_playwright(v: &Value) -> Parsed {
    let mut p = Parsed {
        runner: "playwright".to_string(),
        ..Default::default()
    };
    let mut specs_total = 0u32;
    let mut specs_failed = 0u32;
    walk_playwright(
        &v["suites"],
        "",
        &mut p,
        &mut specs_total,
        &mut specs_failed,
    );
    if let Some(stats) = v.get("stats") {
        let expected = stats["expected"].as_u64().unwrap_or(0) as u32;
        let unexpected = stats["unexpected"].as_u64().unwrap_or(0) as u32;
        let flaky = stats["flaky"].as_u64().unwrap_or(0) as u32;
        let skipped = stats["skipped"].as_u64().unwrap_or(0) as u32;
        p.total = expected + unexpected + flaky + skipped;
        p.failed = unexpected;
        p.skipped = skipped;
        p.flaky_reported = flaky > 0;
        p.duration_ms = stats["duration"].as_f64().unwrap_or(0.0) as u64;
    } else {
        p.total = specs_total;
        p.failed = specs_failed;
    }
    p
}
