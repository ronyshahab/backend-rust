use crate::models::{Plan, PriceEntry, Provider, Recommendation, Requirement};
use serde_json::{Map, Value};
use std::error::Error;
use std::fs;

const COMMON_FEATURES: &[(&str, &[&str])] = &[
    ("free_domain", &["free_domain"]),
    ("free_ssl", &["free_ssl", "ssl"]),
    ("backups", &["backups"]),
    ("cdn", &["cdn"]),
    ("email_accounts", &["email_accounts"]),
    ("websites", &["websites"]),
    ("web_apps", &["web_apps"]),
    ("ai_tools", &["ai_tools"]),
    ("inodes", &["inodes"]),
];

const RAM_KEYS: &[&str] = &["ram", "memory"];
const CPU_KEYS: &[&str] = &["cpu", "vCPU", "vcpu", "cores"];
const STORAGE_KEYS: &[&str] = &["storage", "disk", "disk_space", "ssd_storage"];

// Each inner slice is one "capability". A plan earns credit for a capability
// if ANY feature key containing one of the substrings has a truthy value.
const SECURITY_GROUPS: &[&[&str]] = &[
    &["malware", "virus"],
    &["scan"],
    &["backup"],
    &["firewall", "waf", "ddos"],
    &["ssl"],
    &["security", "2fa", "two_factor", "brute"],
];

const SCALABILITY_GROUPS: &[&[&str]] = &[
    &["domain"],
    &["cdn"],
    &["ssl"],
    &["wordpress"],
    &["websites", "web_apps"],
    &["inodes", "staging"],
];

// ---------------------------------------------------------------------------
// Priority handling
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Priority {
    Saving,
    Speed,
    Security,
    Scalability,
    Balanced,
}

struct Weights {
    resources: f64,
    common: f64,
    price: f64,
    priority: f64,
}

impl Priority {
    // Accepts "saving" | "speed" | "security" | "scalablity" (and the correct spelling).
    fn parse(raw: Option<&str>) -> Self {
        let p = raw.unwrap_or("").trim().to_lowercase();

        if p.contains("sav") || p.contains("price") || p.contains("cheap") || p.contains("cost") {
            Priority::Saving
        } else if p.contains("speed") || p.contains("perf") {
            Priority::Speed
        } else if p.contains("secur") {
            Priority::Security
        } else if p.contains("scal") {
            Priority::Scalability
        } else {
            Priority::Balanced
        }
    }

    // Weights always sum to 1.0. The `priority` slice is the score for the chosen priority.
    fn weights(self) -> Weights {
        match self {
            // Cheapness counts twice: once in `price`, once in `priority`.
            Priority::Saving => Weights { resources: 0.20, common: 0.10, price: 0.40, priority: 0.30 },
            Priority::Speed => Weights { resources: 0.25, common: 0.10, price: 0.15, priority: 0.50 },
            Priority::Security => Weights { resources: 0.15, common: 0.15, price: 0.20, priority: 0.50 },
            Priority::Scalability => Weights { resources: 0.20, common: 0.15, price: 0.15, priority: 0.50 },
            Priority::Balanced => Weights { resources: 0.35, common: 0.30, price: 0.25, priority: 0.10 },
        }
    }
}

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

struct Needs {
    ram: u64,
    cpu: u64,
    storage: u64,
}

fn load_providers(path: &str) -> Result<Vec<Provider>, Box<dyn Error>> {
    let contents = fs::read_to_string(path)?;
    let data: Value = serde_json::from_str(&contents)?;

    let Some(provider_list) = data.as_array() else {
        return Err("Provider JSON must contain an array".into());
    };

    let mut providers = Vec::new();

    for provider_data in provider_list {
        let Some(provider_name) = provider_data.get("provider_name").and_then(Value::as_str) else {
            eprintln!("Skipping provider with missing or invalid provider_name");
            continue;
        };

        let Some(plans_data) = provider_data.get("plans").and_then(Value::as_array) else {
            eprintln!("Skipping provider '{provider_name}': plans is missing or invalid");
            continue;
        };

        let mut plans = Vec::new();

        for (index, plan_data) in plans_data.iter().enumerate() {
            match serde_json::from_value::<Plan>(plan_data.clone()) {
                Ok(plan) => {
                    // Keep the plan if it has at least one usable price, for ANY tenure.
                    if !has_valid_price(&plan) {
                        eprintln!(
                            "Skipping plan {} from '{}': no valid price",
                            index + 1,
                            provider_name
                        );
                        continue;
                    }
                    plans.push(plan);
                }
                Err(error) => {
                    eprintln!(
                        "Skipping malformed plan {} from '{}': {}",
                        index + 1,
                        provider_name,
                        error
                    );
                }
            }
        }

        providers.push(Provider {
            provider_name: provider_name.to_string(),
            plans,
        });
    }

    Ok(providers)
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

// Parse values such as "50k", "$4", "2 GB", "12 months" or "1,000".
fn parse_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let cleaned = s.trim().replace(',', "").replace('$', "");
            let lower = cleaned.to_lowercase();

            if lower.contains("unlimited") || lower.contains("unmetered") {
                return Some(f64::INFINITY);
            }

            let mut number_text = String::new();
            let mut suffix = String::new();
            let mut number_started = false;
            let mut decimal_seen = false;

            for ch in lower.chars() {
                if ch.is_ascii_digit() {
                    number_text.push(ch);
                    number_started = true;
                } else if ch == '.' && !decimal_seen {
                    number_text.push(ch);
                    number_started = true;
                    decimal_seen = true;
                } else if number_started {
                    suffix.push(ch);
                } else if ch.is_whitespace() {
                    continue;
                } else {
                    return None;
                }
            }

            let number: f64 = number_text.parse().ok()?;

            // Only a standalone "k" / "m" is a multiplier, so "12 months" and "2 MB" are not scaled.
            let token = suffix.split_whitespace().next().unwrap_or("");
            let multiplier = match token {
                "k" => 1_000.0,
                "m" => 1_000_000.0,
                _ => 1.0,
            };

            Some(number * multiplier)
        }
        _ => None,
    }
}

// Convert a feature into a comparable numeric value.
fn to_f64(value: &Value) -> f64 {
    match value {
        Value::Bool(true) => f64::INFINITY,
        Value::Bool(false) | Value::Null => 0.0,
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => {
            let lower = s.to_lowercase();

            if lower.contains("unlimited") || lower.contains("unmetered") {
                f64::INFINITY
            } else if lower == "yes" || lower == "true" {
                1.0
            } else if lower == "no" || lower == "false" || lower.is_empty() {
                0.0
            } else {
                parse_number(&Value::String(s.clone())).unwrap_or(1.0)
            }
        }
        _ => 0.0,
    }
}

fn get_feature(features: &Map<String, Value>, aliases: &[&str]) -> f64 {
    aliases
        .iter()
        .filter_map(|key| features.get(*key))
        .map(to_f64)
        .fold(0.0, f64::max)
}

// True if any feature whose key contains one of `needles` has a truthy value.
fn has_feature_like(features: &Map<String, Value>, needles: &[&str]) -> bool {
    features.iter().any(|(key, value)| {
        let key = key.to_lowercase();
        needles.iter().any(|n| key.contains(n)) && to_f64(value) > 0.0
    })
}

fn group_coverage(features: &Map<String, Value>, groups: &[&[&str]]) -> f64 {
    let hits = groups.iter().filter(|g| has_feature_like(features, g)).count();
    hits as f64 / groups.len() as f64
}

// 0..1 score of `value` relative to `max`, handling unlimited (infinite) values.
fn relative(value: f64, max: f64) -> f64 {
    if max <= 0.0 {
        0.0
    } else if value.is_infinite() {
        1.0
    } else if max.is_infinite() {
        if value > 0.0 { 0.5 } else { 0.0 }
    } else {
        (value / max).clamp(0.0, 1.0)
    }
}

// ---------------------------------------------------------------------------
// Pricing (works for any tenure)
// ---------------------------------------------------------------------------

fn parse_price(price: &str) -> Option<f64> {
    let cleaned = price.trim().replace('$', "").replace(',', "");

    let number: String = cleaned
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();

    let value: f64 = number.parse().ok()?;

    if value.is_finite() && value >= 0.0 {
        Some(value)
    } else {
        None
    }
}

// Does the plan have at least one parseable price, regardless of tenure?
fn has_valid_price(plan: &Plan) -> bool {
    plan.prices
        .as_ref()
        .map(|prices| prices.iter().any(|e| parse_price(&e.price).is_some()))
        .unwrap_or(false)
}

// Pick the price for the requested tenure (in months).
// An exact tenure match is distance 0 so it always wins. Otherwise the closest
// available tenure is used, and ties go to the shorter commitment.
// The returned PriceEntry carries the tenure that was actually used.
fn pick_price(plan: &Plan, tenure: f64) -> Option<(PriceEntry, f64)> {
    plan.prices
        .as_ref()?
        .iter()
        .filter_map(|entry| parse_price(&entry.price).map(|value| (entry, value)))
        .min_by(|(a, _), (b, _)| {
            let da = (a.tenure as f64 - tenure).abs();
            let db = (b.tenure as f64 - tenure).abs();

            da.total_cmp(&db)
                .then_with(|| (a.tenure as f64).total_cmp(&(b.tenure as f64)))
        })
        .map(|(entry, value)| (entry.clone(), value))
}

// ---------------------------------------------------------------------------
// Requirements
// ---------------------------------------------------------------------------

fn required_resources(kind: &str, traffic: u64) -> Needs {
    let tier = if traffic <= 20_000 {
        0
    } else if traffic <= 50_000 {
        1
    } else {
        2
    };

    // Handles "ecommerce", "blog | website", "blog-website", "wordpress", ...
    let normalized = kind.to_lowercase().replace(['-', ' ', '_', '|'], "");

    let table: [(u64, u64, u64); 3] = match normalized.as_str() {
        "ecommerce" => [(2, 2, 30), (4, 3, 40), (6, 4, 50)],
        "wordpress" => [(1, 1, 10), (2, 2, 15), (3, 3, 20)],
        "blog" | "website" | "blogwebsite" => [(1, 1, 10), (1, 1, 15), (2, 2, 20)],
        // Unknown types fall back to the ecommerce requirements.
        _ => [(2, 2, 30), (4, 3, 40), (6, 4, 50)],
    };

    let (ram, cpu, storage) = table[tier];
    Needs { ram, cpu, storage }
}

// ---------------------------------------------------------------------------
// Stats across all eligible plans
// ---------------------------------------------------------------------------

struct Stats {
    common_max: Vec<f64>,
    max_ram: f64,
    max_cpu: f64,
    max_storage: f64,
    min_price: f64,
    max_price: f64,
}

fn collect_stats(providers: &[Provider], tenure: f64) -> Stats {
    let mut stats = Stats {
        common_max: vec![0.0; COMMON_FEATURES.len()],
        max_ram: 0.0,
        max_cpu: 0.0,
        max_storage: 0.0,
        min_price: f64::INFINITY,
        max_price: 0.0,
    };

    for provider in providers {
        for plan in &provider.plans {
            let Some((_, price)) = pick_price(plan, tenure) else {
                continue;
            };

            stats.min_price = stats.min_price.min(price);
            stats.max_price = stats.max_price.max(price);

            let Some(features) = plan.features.as_ref() else {
                continue;
            };

            for (i, (_, aliases)) in COMMON_FEATURES.iter().enumerate() {
                stats.common_max[i] = stats.common_max[i].max(get_feature(features, aliases));
            }

            stats.max_ram = stats.max_ram.max(get_feature(features, RAM_KEYS));
            stats.max_cpu = stats.max_cpu.max(get_feature(features, CPU_KEYS));
            stats.max_storage = stats.max_storage.max(get_feature(features, STORAGE_KEYS));
        }
    }

    stats
}

// ---------------------------------------------------------------------------
// Scoring
// ---------------------------------------------------------------------------

// How well the plan meets the minimum ram/cpu/storage for this site type + traffic.
fn resource_score(features: &Map<String, Value>, needs: &Needs) -> f64 {
    let ram = get_feature(features, RAM_KEYS);
    let cpu = get_feature(features, CPU_KEYS);
    let storage = get_feature(features, STORAGE_KEYS);

    let ram_score = (ram / needs.ram as f64).clamp(0.0, 1.0);
    let cpu_score = (cpu / needs.cpu as f64).clamp(0.0, 1.0);
    let storage_score = (storage / needs.storage as f64).clamp(0.0, 1.0);

    (ram_score + cpu_score + storage_score) / 3.0
}

fn common_score(features: &Map<String, Value>, stats: &Stats) -> f64 {
    let mut total = 0.0;
    let mut count = 0;

    for (i, (_, aliases)) in COMMON_FEATURES.iter().enumerate() {
        let max_value = stats.common_max[i];

        // Ignore features that no eligible plan provides.
        if max_value <= 0.0 {
            continue;
        }

        total += relative(get_feature(features, aliases), max_value);
        count += 1;
    }

    if count == 0 { 0.5 } else { total / count as f64 }
}

// Budget fit: 1.0 within budget, fading to 0.0 at double the budget.
fn price_score(price: f64, budget: Option<f64>) -> f64 {
    match budget {
        None => 0.5,
        Some(b) if b <= 0.0 => if price == 0.0 { 1.0 } else { 0.0 },
        Some(b) if price <= b => 1.0,
        Some(b) => (2.0 - price / b).clamp(0.0, 1.0),
    }
}

// Priority-specific score, 0..1.
fn priority_score(
    priority: Priority,
    features: &Map<String, Value>,
    price: f64,
    stats: &Stats,
) -> f64 {
    match priority {
        // Cheapest eligible plan = 1.0, most expensive = 0.0.
        Priority::Saving => {
            let range = stats.max_price - stats.min_price;
            if !range.is_finite() || range <= f64::EPSILON {
                0.5
            } else {
                1.0 - ((price - stats.min_price) / range).clamp(0.0, 1.0)
            }
        }
        // ram, cpu and storage relative to the best plan available.
        Priority::Speed => {
            let ram = relative(get_feature(features, RAM_KEYS), stats.max_ram);
            let cpu = relative(get_feature(features, CPU_KEYS), stats.max_cpu);
            let storage = relative(get_feature(features, STORAGE_KEYS), stats.max_storage);
            (ram + cpu + storage) / 3.0
        }
        Priority::Security => group_coverage(features, SECURITY_GROUPS),
        Priority::Scalability => group_coverage(features, SCALABILITY_GROUPS),
        Priority::Balanced => 0.5,
    }
}

fn recommendation_score(
    features: &Map<String, Value>,
    needs: &Needs,
    price: f64,
    budget: Option<f64>,
    priority: Priority,
    stats: &Stats,
) -> f64 {
    let w = priority.weights();

    resource_score(features, needs) * w.resources
        + common_score(features, stats) * w.common
        + price_score(price, budget) * w.price
        + priority_score(priority, features, price, stats) * w.priority
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

fn recommend(
    requirement: &Requirement,
    providers: &[Provider],
    top_n: usize,
) -> Vec<Recommendation> {
    let traffic = parse_number(&requirement.traffic)
        .filter(|t| t.is_finite() && *t >= 0.0)
        .unwrap_or(20_000.0) as u64;
    let tenure = parse_number(&requirement.tenure).unwrap_or(12.0);
    let budget = requirement.budget.as_ref().and_then(parse_number);
    let priority = Priority::parse(requirement.priority.as_deref());

    let needs = required_resources(&requirement.types, traffic);
    let stats = collect_stats(providers, tenure);

    let mut scored: Vec<(f64, Recommendation)> = Vec::new();

    // Every plan is evaluated, not just one per provider.
    for provider in providers {
        for plan in &provider.plans {
            let Some((price_entry, price_value)) = pick_price(plan, tenure) else {
                continue;
            };

            let features = plan.features.clone().unwrap_or_default();
            let score =
                recommendation_score(&features, &needs, price_value, budget, priority, &stats);

            scored.push((
                score,
                Recommendation {
                    provider: provider.provider_name.clone(),
                    plan_name: plan.plan_name.clone(),
                    price: price_entry,
                    features,
                    confidence: (score * 100.0).round() / 100.0,
                },
            ));
        }
    }

    // Sort on the unrounded score so rounding doesn't create artificial ties.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(top_n);
    scored.into_iter().map(|(_, r)| r).collect()
}

pub fn recommend_from_files(
    requirements: &Requirement,
) -> Result<Vec<Recommendation>, Box<dyn Error>> {
    let providers = load_providers("src/json/output.json")?;
    Ok(recommend(requirements, &providers, 5))
}