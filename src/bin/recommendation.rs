
#[path = "../models.rs"]
mod models;

use models::{Plan, PriceEntry, Provider, Recommendation, Requirement};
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

const W_RESOURCES: f64 = 0.35;
const W_COMMON: f64 = 0.30;
const W_PRICE: f64 = 0.25;
const W_PRIORITY: f64 = 0.10;

struct Needs {
    ram: f64,
    cpu: f64,
    storage: f64,
}


fn load_providers(path: &str) -> Result<Vec<Provider>, Box<dyn Error>> {
    let contents = fs::read_to_string(path)?;
    let data: Value = serde_json::from_str(&contents)?;

    let Some(provider_list) = data.as_array() else {
        return Err("Provider JSON must contain an array".into());
    };

    let mut providers = Vec::new();

    for provider_data in provider_list {
        let Some(provider_name) = provider_data
            .get("provider_name")
            .and_then(Value::as_str)
        else {
            eprintln!("Skipping provider with missing or invalid provider_name");
            continue;
        };

        let Some(plans_data) = provider_data
            .get("plans")
            .and_then(Value::as_array)
        else {
            eprintln!("Skipping provider '{provider_name}': plans is missing or invalid");
            continue;
        };

        let mut plans = Vec::new();

        for (index, plan_data) in plans_data.iter().enumerate() {
            match serde_json::from_value::<Plan>(plan_data.clone()) {
                Ok(plan) => {
                    if pick_price(&plan, 12.0).is_none() {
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


// Parse values such as "50k", "$4", "2 GB", or "1,000".
fn parse_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let cleaned = s
                .trim()
                .replace(',', "")
                .replace('$', "");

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
                } else if ch == '.' && !decimal_seen && !number_started {
                    number_text.push(ch);
                    number_started = true;
                    decimal_seen = true;
                } else if ch == '.' && !decimal_seen && number_started {
                    number_text.push(ch);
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
            let suffix = suffix.trim();

            let multiplier = if suffix.starts_with('k') {
                1_000.0
            } else if suffix.starts_with('m') {
                1_000_000.0
            } else {
                1.0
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

fn parse_price(price: &str) -> Option<f64> {
    let cleaned = price
        .trim()
        .replace('$', "")
        .replace(',', "");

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

// Select the price entry closest to the requested tenure.
// A plan with missing, null, empty, or invalid prices is skipped.
fn pick_price(plan: &Plan, tenure: f64) -> Option<(PriceEntry, f64)> {
    plan.price
        .as_ref()?
        .iter()
        .filter_map(|entry| {
            parse_price(&entry.price).map(|value| (entry, value))
        })
        .min_by(|(a, _), (b, _)| {
            let distance_a = (a.tenure as f64 - tenure).abs();
            let distance_b = (b.tenure as f64 - tenure).abs();

            distance_a.total_cmp(&distance_b)
        })
        .map(|(entry, value)| (entry.clone(), value))
}

fn required_resources(kind: &str, traffic: f64) -> Needs {
    let tier = if traffic <= 20_000.0 {
        0
    } else if traffic <= 50_000.0 {
        1
    } else {
        2
    };

    let normalized = kind
        .to_lowercase()
        .replace(['-', ' ', '_'], "");

    let table: [(f64, f64, f64); 3] = match normalized.as_str() {
        "ecommerce" => [
            (2.0, 2.0, 30.0),
            (4.0, 3.0, 40.0),
            (6.0, 4.0, 50.0),
        ],
        "wordpress" => [
            (1.0, 1.0, 10.0),
            (2.0, 2.0, 15.0),
            (3.0, 3.0, 20.0),
        ],
        "blog" | "website" => [
            (1.0, 1.0, 10.0),
            (1.0, 1.0, 15.0),
            (2.0, 2.0, 20.0),
        ],
        // Web apps currently use the ecommerce resource requirements.
        _ => [
            (2.0, 2.0, 30.0),
            (4.0, 3.0, 40.0),
            (6.0, 4.0, 50.0),
        ],
    };

    let (ram, cpu, storage) = table[tier];

    Needs { ram, cpu, storage }
}

fn resource_score(features: &Map<String, Value>, needs: &Needs) -> f64 {
    let ram = get_feature(features, &["ram", "memory"]);
    let cpu = get_feature(features, &["cpu", "vCPU", "vcpu", "cores"]);
    let storage = get_feature(
        features,
        &["storage", "disk", "disk_space", "ssd_storage"],
    );

    let ram_score = (ram / needs.ram).clamp(0.0, 1.0);
    let cpu_score = (cpu / needs.cpu).clamp(0.0, 1.0);
    let storage_score = (storage / needs.storage).clamp(0.0, 1.0);

    (ram_score + cpu_score + storage_score) / 3.0
}

fn common_score(
    features: &Map<String, Value>,
    maxes: &[(f64, bool)],
) -> f64 {
    let mut total = 0.0;
    let mut count = 0;

    for (index, (_, aliases)) in COMMON_FEATURES.iter().enumerate() {
        let max_value = maxes[index].0;

        // Ignore features that no eligible plan provides.
        if max_value <= 0.0 {
            continue;
        }

        let value = get_feature(features, aliases);

        let score = if value.is_infinite() {
            1.0
        } else if max_value.is_infinite() {
            if value > 0.0 { 0.5 } else { 0.0 }
        } else {
            (value / max_value).clamp(0.0, 1.0)
        };

        total += score;
        count += 1;
    }

    if count == 0 {
        0.5
    } else {
        total / count as f64
    }
}

fn price_score(price: f64, budget: Option<f64>) -> f64 {
    match budget {
        None => 0.5,
        Some(budget) if budget <= 0.0 => {
            if price == 0.0 { 1.0 } else { 0.0 }
        }
        Some(budget) if price <= budget => 1.0,
        Some(budget) => (2.0 - price / budget).clamp(0.0, 1.0),
    }
}

fn priority_score(
    features: &Map<String, Value>,
    priority: Option<&str>,
) -> f64 {
    let priority = priority.unwrap_or("").to_lowercase();

    if priority.contains("ease")
        || priority.contains("beginner")
        || priority.contains("newbie")
    {
        let checks = [
            get_feature(features, &["control_panel", "control_panel_included"]),
            get_feature(features, &["wordpress", "wordpress_support"]),
            get_feature(features, &["ai_tools"]),
            get_feature(features, &["backups"]),
        ];

        checks.iter().map(|v| if *v > 0.0 { 1.0 } else { 0.0 }).sum::<f64>()
            / checks.len() as f64
    } else if priority.contains("performance") {
        let ram = get_feature(features, &["ram", "memory"]);
        let cpu = get_feature(features, &["cpu", "vCPU", "vcpu", "cores"]);

        let ram_score = if ram.is_infinite() {
            1.0
        } else {
            (ram / 4.0).clamp(0.0, 1.0)
        };

        let cpu_score = if cpu.is_infinite() {
            1.0
        } else {
            (cpu / 3.0).clamp(0.0, 1.0)
        };

        let cdn = get_feature(features, &["cdn"]);
        let caching = get_feature(features, &["dynamic_caching", "caching"]);

        (ram_score + cpu_score
            + if cdn > 0.0 { 1.0 } else { 0.0 }
            + if caching > 0.0 { 1.0 } else { 0.0 })
            / 4.0
    } else {
        0.5
    }
}

fn recommendation_score(
    features: &Map<String, Value>,
    needs: &Needs,
    price: f64,
    budget: Option<f64>,
    priority: Option<&str>,
    maxes: &[(f64, bool)],
) -> f64 {
    let resources = resource_score(features, needs);
    let common = common_score(features, maxes);
    let price = price_score(price, budget);
    let priority = priority_score(features, priority);

    resources * W_RESOURCES
        + common * W_COMMON
        + price * W_PRICE
        + priority * W_PRIORITY
}

fn recommend(
    requirement: &Requirement,
    providers: &[Provider],
    top_n: usize,
) -> Vec<Recommendation> {
    let traffic = parse_number(&requirement.traffic).unwrap_or(20_000.0);
    let tenure = parse_number(&requirement.tenure).unwrap_or(12.0);
    let budget = requirement.budget.as_ref().and_then(parse_number);

    let needs = required_resources(&requirement.types, traffic);

    // Find maximum feature values across plans with valid prices only.
    let mut maxes: Vec<(f64, bool)> =
        vec![(0.0, false); COMMON_FEATURES.len()];

    for provider in providers {
        for plan in &provider.plans {
            if pick_price(plan, tenure).is_none() {
                continue;
            }

            let features = plan.features.as_ref();

            for (index, (_, aliases)) in COMMON_FEATURES.iter().enumerate() {
                let value = features
                    .map(|f| get_feature(f, aliases))
                    .unwrap_or(0.0);

                if value > maxes[index].0 || value.is_infinite() {
                    maxes[index].0 = value;
                }
            }
        }
    }

    let mut recommendations = Vec::new();

    // Evaluate every plan, not just one plan per provider.
    for provider in providers {
        for plan in &provider.plans {
            // Plans without a valid price are excluded.
            let Some((price_entry, price_value)) = pick_price(plan, tenure)
            else {
                continue;
            };

            let features = plan.features.clone().unwrap_or_default();

            let score = recommendation_score(
                &features,
                &needs,
                price_value,
                budget,
                requirement.priority.as_deref(),
                &maxes,
            );

            recommendations.push(Recommendation {
                provider: provider.provider_name.clone(),
                plan_name: plan.plan_name.clone(),
                price: price_entry,
                features,
                confidence: (score * 100.0).round() / 100.0,
            });
        }
    }

    recommendations.sort_by(|a, b| {
        b.confidence.total_cmp(&a.confidence)
    });

    recommendations.truncate(top_n);
    recommendations
}


fn recommend_from_files(
    requirement_file: &str,
    providers_file: &str,
) -> Result<Vec<Recommendation>, Box<dyn Error>> {
    let requirement_json = fs::read_to_string(requirement_file)?;
    let requirement: Requirement = serde_json::from_str(&requirement_json)?;

    let providers = load_providers(providers_file)?;

    Ok(recommend(&requirement, &providers, 5))
}


fn main() -> Result<(), Box<dyn Error>> {


    let recommendations = recommend_from_files(
        "./src/json/requirement.json",
        "./src/json/output.json",
    )?;

    let output = serde_json::to_string_pretty(&recommendations)?;
    println!("{output}");

    Ok(())
}
