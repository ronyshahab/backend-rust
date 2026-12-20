use serde_json::{json, Value};
use std::{collections::HashSet, error::Error, fs::File, io::{BufReader, BufWriter, Write}, path::PathBuf};

fn provider_file(kind: &str) -> Option<PathBuf> {
    let filename = match kind {
        "webhosting" => "webhosting.json",
        "wordpress" => "wordpress.json",
        "cloudhosting" => "cloudhosting.json",
        "resellerhosting" => "resellerhosting.json",
        "linuxvpsserver" => "linuxvpsserver.json",
        "windowsvpsserver" => "windowsvpsserver.json",
        "managedvpsserver" => "managedvpsserver.json",
        "managedwindowsvpsserver" => "managedwindowsvpsserver.json",
        "dedicatedlinuxserver" => "dedicatedlinuxserver.json",
        "dedicatedwindowsserver" => "dedicatedwindowsserver.json",
        "managedDedicatedLinuxServer" => "managedDedicatedLinuxServer.json",
        "managedDedicatedWindowsServer" => "managedDedicatedWindowsServer.json",
        _ => return None,
    };

    Some(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("json")
            .join("types")
            .join(filename),
    )
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}

// Use only aliases with equivalent units and meaning.
fn capacity(features: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|&key| {
        let value = features.get(key)?;
        match value {
            Value::Bool(true) => Some(f64::INFINITY),
            Value::Bool(false) | Value::Null => None,
            value => number(value),
        }
    })
}

fn enabled(features: &Value, names: &[&str]) -> bool {
    names.iter().any(|key| features[*key].as_bool() == Some(true))
}

fn visit_providers<'a>(data: &'a Value, visit: &mut impl FnMut(&'a Value)) {
    match data {
        Value::Array(items) => {
            for item in items { visit_providers(item, visit); }
        }
        Value::Object(_) if data["plans"].is_array() => visit(data),
        _ => {}
    }
}

fn required(input: &Value, keys: &[&str]) -> Result<f64, String> {
    capacity(input, keys).ok_or_else(|| format!("{} must be a non-negative number or true", keys[0]))
}

const CPU_KEYS: &[&str] = &["cpu_core", "cpu_cores", "vcpus", "vcpu", "cpu"];
const VISIT_KEYS: &[&str] = &["monthly_traffic", "monthly_visit", "monthly_visits",
    "monthly_visitors", "visitors_per_month", "traffic"];
const BANDWIDTH_KEYS: &[&str] = &["bandwidth_gb", "bandwidth"];
const REFUND_KEYS: &[&str] = &["moneyback_days", "money_back_days", "money_back_guarantee_days",
    "moneyback", "money_back_guarantee"];

fn backup_days(f: &Value) -> Option<f64> {
    let positive = |key: &str| number(&f[key]).filter(|n| *n > 0.0);
    positive("backup_interval_days")
        .or_else(|| positive("backup_interval_hours").map(|hours| hours / 24.0))
        .or_else(|| positive("backup"))
        .or_else(|| positive("backups"))
        .or_else(|| enabled(f, &["backup", "backups", "daily_backups", "automated_daily_backups"]).then_some(1.0))
}

struct Offer<'a> {
    provider: &'a str,
    plan: &'a str,
    source_plan: &'a Value,
    tenure: u64,
    price: Option<f64>,
    renewal: Option<f64>,
    score: f64,
    bonus_points: u8,
    websites: f64,
    backup_interval: f64,
    refund_days: f64,
    visits: f64,
    unlimited: usize,
    cpu: f64,
    ram: f64,
    storage: f64,
    nvme: bool,
}

fn recommend(input: &Value) -> Result<Vec<Value>, Box<dyn Error>> {
    let kind = input["type"].as_str().ok_or("Missing hosting type")?;
    let path = provider_file(kind).ok_or("Unsupported hosting type")?;
    let file = File::open(&path).map_err(|err| format!("Could not open {}: {err}", path.display()))?;
    let currency = input["currency"].as_str().unwrap_or("usd").to_lowercase();
    let price_key = match currency.as_str() {
        "usd" => "price",
        "inr" => "price_inr",
        "eur" => "price_eur",
        "gbp" => "price_gbp",
        _ => return Err("Unsupported currency".into()),
    };

    let data: Value = serde_json::from_reader(BufReader::new(file))?;
    let priority = input["priority"].as_str().unwrap_or("");
    let frustration = input["frustration"].as_str().unwrap_or("");
    let ram_required = required(input, &["ram", "ram_gb"])?;
    let storage_required = required(input, &["storage", "storage_gb"])?;
    let cpu_required = required(input, CPU_KEYS)?;
    let tenure_required = input["tenure"].as_u64().ok_or("Missing tenure")?;
    let target = number(&input["price"]).ok_or("Missing price")?;
    let backup_required = backup_days(input);
    let websites_required = capacity(input, &["website", "websites"]);
    let refund_required = capacity(input, REFUND_KEYS);
    let visits_required = capacity(input, VISIT_KEYS);
    let bandwidth_required = capacity(input, BANDWIDTH_KEYS);
    let cpanel_required = enabled(input, &["cpanel"]);
    let ip_required = enabled(input, &["dedicated_ip"]);
    let security_required = enabled(input, &["security"]);
    let ssl_required = enabled(input, &["free_ssl"]);
    let domain_required = enabled(input, &["include_domain", "free_domain"]);
    let cdn_required = enabled(input, &["cdn", "cdn_required"]);

    let compare = |a: &Offer, b: &Offer| {
        (b.score + f64::from(b.bonus_points)).max(0.0)
            .total_cmp(&(a.score + f64::from(a.bonus_points)).max(0.0))
            .then_with(|| {
                if priority == "cost" {
                    a.price.unwrap_or(f64::INFINITY).total_cmp(&b.price.unwrap_or(f64::INFINITY))
                } else if priority == "fast" {
                    a.price.map_or(f64::INFINITY, |p| (p - target).abs())
                        .total_cmp(&b.price.map_or(f64::INFINITY, |p| (p - target).abs()))
                        .then_with(|| b.cpu.total_cmp(&a.cpu))
                        .then_with(|| b.ram.total_cmp(&a.ram))
                        .then_with(|| b.nvme.cmp(&a.nvme))
                        .then_with(|| b.storage.total_cmp(&a.storage))
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| b.websites.total_cmp(&a.websites))
            .then_with(|| a.backup_interval.total_cmp(&b.backup_interval))
            .then_with(|| b.refund_days.total_cmp(&a.refund_days))
            .then_with(|| b.visits.total_cmp(&a.visits))
            .then_with(|| b.unlimited.cmp(&a.unlimited))
            .then_with(|| a.price.unwrap_or(f64::INFINITY).total_cmp(&b.price.unwrap_or(f64::INFINITY)))
            .then_with(|| a.tenure.cmp(&b.tenure))
            .then_with(|| a.provider.cmp(b.provider))
            .then_with(|| a.plan.cmp(b.plan))
    };

    let mut offers: Vec<Offer<'_>> = Vec::new();
    visit_providers(&data, &mut |provider| {
        let name = provider["provider_name"].as_str()
            .or_else(|| provider["provider"].as_str())
            .unwrap_or("Unknown provider").trim();

        for plan in provider["plans"].as_array().unwrap() {
            let matches_type = plan["type"].as_str() == Some(kind);

            let f = &plan["features"];
            let ram = capacity(f, &["ram", "ram_gb"]);
            let storage = capacity(f, &["storage", "storage_gb"]);
            let cpu = capacity(f, CPU_KEYS);
            let bandwidth = capacity(f, BANDWIDTH_KEYS);
            let unlimited = [ram, storage, cpu, bandwidth].iter()
                .filter(|&&n| n == Some(f64::INFINITY)).count();
            let mut score: f64 = 10.0;
            for (available, minimum) in [(ram, ram_required), (storage, storage_required), (cpu, cpu_required)] {
                if available.is_none_or(|n| n < minimum) {
                    score -= 2.0;
                }
            }
            let nvme = f["storage_type"].as_str().unwrap_or("").to_ascii_uppercase().contains("NVME");
            if matches!(frustration, "slow website" | "value slow website") {
                let ram_type = f["ram_type"].as_str().unwrap_or("").to_uppercase();
                if ram_type.contains("DDR4") || !nvme {
                    score -= 1.0;
                }
            }

        
            let websites = if enabled(f, &["unlimited_websites"]) {
                f64::INFINITY
            } else {
                capacity(f, &["websites", "website"]).unwrap_or(1.0)
            };

            let visits = capacity(f, VISIT_KEYS);
            let refund = capacity(f, REFUND_KEYS);
            let interval = backup_days(f);
            for (minimum, actual) in [
                (websites_required, Some(websites)),
                (visits_required, visits),
                (refund_required, refund),
                (bandwidth_required, bandwidth),
            ] {
                if minimum.is_some_and(|min| actual.is_none_or(|n| n < min)) {
                    score -= 1.0;
                }
            }
            if backup_required.is_some_and(|days| interval.is_none_or(|n| n > days)) {
                score -= 1.0;
            }

            let dedicated_ip = enabled(f, &["free_dedicated_ip", "dedicated_ip"])
                || capacity(f, &["dedicated_ips", "dedicated_ip_count", "dedicated_ip"])
                    .is_some_and(|count| count >= 1.0);
            let cpanel = enabled(f, &["cpanel"])
                || f["control_panel"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("cpanel"));
            for (requested, included) in [
                (ip_required, dedicated_ip),
                (cpanel_required, cpanel),
                (security_required, enabled(f, &["security", "firewall", "malware_scanning", "ddos_protection"])),
            ] {
                if requested && !included {
                    score -= 1.0;
                }
            }

            let mut bonus_points = 0;
            for (requested, included) in [
                (ssl_required, enabled(f, &["free_ssl", "free_ssl_certificate"])),
                (domain_required, enabled(f, &["free_domain"])),
                (cdn_required, enabled(f, &["cdn", "free_cdn", "cloudflare_cdn"])),
            ] {
                if requested {
                    if included { bonus_points += 1; } else { score -= 1.0; }
                }
            }
            // Emit one result per source plan, even if no exact quote exists.
            let exact_quote = |rows: &Value| {
                rows.as_array()?.iter()
                    .filter(|row| row["tenure"].as_u64() == Some(tenure_required))
                    .filter_map(|row| number(&row[price_key]))
                    .min_by(f64::total_cmp)
            };
            let price = exact_quote(&plan["prices"]);
            let renewal = exact_quote(&plan["renewal_price"]);
            let mut offer_score = score;
            offer_score -= match price {
                None => 2.0,
                Some(p) if p > target && target > 0.0 => (p - target) / target,
                Some(p) if p > target => 2.0,
                Some(_) => 0.0,
            };
            if matches!(frustration, "high renewal close" | "high renewal cost")
                && !matches!((price, renewal), (Some(p), Some(r)) if r <= p * 1.5)
            {
                offer_score -= 1.0;
            }
            if matches!(priority, "future growth" | "future_growth")
                && !matches!((price, renewal), (Some(p), Some(r)) if r <= p * 1.1)
            {
                offer_score -= 1.0;
            }

            let candidate = Offer {
                provider: name,
                source_plan: plan,
                plan: plan["plan_name"].as_str().unwrap_or("Unnamed plan"),
                tenure: tenure_required, price, renewal, score: offer_score, unlimited, bonus_points,
                // Equal values disable a tie-breaker when that feature was not requested.
                websites: websites_required.map_or(0.0, |_| websites),
                backup_interval: backup_required.and(interval).unwrap_or(f64::INFINITY),
                refund_days: refund_required.and(refund).unwrap_or(0.0),
                visits: visits_required.and(visits).unwrap_or(0.0),
                cpu: cpu.unwrap_or(0.0), ram: ram.unwrap_or(0.0),
                storage: storage.unwrap_or(0.0), nvme,
            };
            offers.push(candidate);
        }
    });

    offers.sort_by(compare);
    Ok(offers.into_iter().enumerate().map(|(index, o)| json!({
        "rank": index + 1,
        "provider_name": o.provider,
        "plan": o.source_plan,
        "score": o.score.max(0.0),
        "bonus_points": o.bonus_points,
        "ranking_score": (o.score + f64::from(o.bonus_points)).max(0.0),
        "tenure": o.tenure,
        "currency": currency,
        "monthly_price": o.price,
        "monthly_renewal_price": o.renewal
    })).collect())
}

fn main() -> Result<(), Box<dyn Error>> {
    let input = json!({
        "type": "cloudhosting",
        "ram": 1,
        "storage": 25,
        "cpu_core": 1,
        // "website": 5,
        "tenure": 12,
        "currency": "usd",
        "price": 7.00,
        "priority": "cost",
        // "include_domain": true,
        // "monthly_traffic": 5000,
        // "moneyback": 30,
        "dedicated_ip": 2,
        "frustration": "poor customer support",
        // "cdn": true,
        "experience": "beginner",
        // "backup": 7,
        // "security": true,
        // "free_ssl": true
    });

    let results = recommend(&input)?;

    // let output = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/json/types/recommendations.json");
    // let mut writer = BufWriter::new(File::create(&output)?);
    // serde_json::to_writer_pretty(&mut writer, &results)?;
    // writer.write_all(b"\n")?;
    // writer.flush()?;

    let mut seen = HashSet::new();
    let shortlist: Vec<&Value> = results.iter()
        .filter(|offer| {
            let provider = offer["provider_name"].as_str().unwrap_or("Unknown provider");
            seen.insert(provider.trim().to_ascii_lowercase())
        })
        .take(4)
        .collect();
    println!("{}", serde_json::to_string_pretty(&shortlist)?);
    Ok(())
}
