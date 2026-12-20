use serde_json::{json, Value};
use std::{error::Error, fs::File, io::BufReader, path::PathBuf};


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
fn capacity(features: &Value, names: &[&str]) -> Option<f64> {
    names.iter().find_map(|key| {
        let value = &features[*key];
        if value == &Value::Bool(true) {
            Some(f64::INFINITY)
        } else {
            number(value)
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
    let value = keys.iter().find_map(|key| input.get(*key));
    value.and_then(number).ok_or_else(|| format!("{} must be a non-negative JSON number", keys[0]))
}

struct Offer<'a> {
    provider: &'a str,
    plan: &'a str,
    source_plan: &'a Value,
    tenure: u64,
    price: f64,
    renewal: Option<f64>,
    score: f64,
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
    let cpu_required = required(input, &["cpu_core", "cpu_cores"])?;
    let tenure_required = input["tenure"].as_u64().ok_or("Missing tenure")?;
    let target = number(&input["price"]).ok_or("Missing price")?;
    let backup_required = input["backup"].as_f64();
    let websites_required = input["website"].as_f64().or_else(|| input["websites"].as_f64());
    let cpanel = input["cpanel"].as_bool().unwrap_or(false);
    let moneyback_required = input["moneyback"].as_f64();
    let dedicated_ip_required = input["dedicated_ip"].as_bool().unwrap_or(false);
    let free_ssl_required = input["free_ssl"].as_bool().unwrap_or(false);
    let free_domain_required = input["include_domain"].as_bool().unwrap_or(false);
    let cdn_required = input["cdn"].as_bool().unwrap_or(false);
    let monthly_traffic_required = input["monthly_visit"].as_f64().or_else(|| input["bandwidth"].as_f64());


    let compare = |a: &Offer, b: &Offer| {
        b.score.total_cmp(&a.score)
            .then_with(|| {
                if priority == "cost" {
                    a.price.total_cmp(&b.price)
                } else if priority == "fast" {
                    (a.price - target).abs().total_cmp(&(b.price - target).abs())
                        .then_with(|| b.cpu.total_cmp(&a.cpu))
                        .then_with(|| b.ram.total_cmp(&a.ram))
                        .then_with(|| b.nvme.cmp(&a.nvme))
                        .then_with(|| b.storage.total_cmp(&a.storage))
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| b.unlimited.cmp(&a.unlimited))
            .then_with(|| a.price.total_cmp(&b.price))
            .then_with(|| a.tenure.cmp(&b.tenure))
            .then_with(|| a.provider.cmp(b.provider))
            .then_with(|| a.plan.cmp(b.plan))
    };

    let mut best: Vec<Offer<'_>> = Vec::with_capacity(4);
    visit_providers(&data, &mut |provider| {
        let name = provider["provider_name"].as_str()
            .or_else(|| provider["provider"].as_str())
            .unwrap_or("Unknown provider").trim();

        for plan in provider["plans"].as_array().unwrap() {
            if plan["type"].as_str() != Some(kind) {
                continue;
            }

            let f = &plan["features"];
            let ram = capacity(f, &["ram", "ram_gb"]);
            let storage = capacity(f, &["storage", "storage_gb"]);
            let cpu = ["cpu_cores", "cpu_core", "vcpus", "vcpu", "cpu"]
                .iter().find_map(|key| number(&f[*key]));
            let bandwidth = capacity(f, &["bandwidth"]);
            let unlimited = [ram, storage, bandwidth].into_iter()
                .filter(|n| *n == Some(f64::INFINITY)).count();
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

            for (requested, actual) in [
                ("website", Some(websites)),
                ("bandwidth", bandwidth),
                ("traffic", capacity(f, &["monthly_visitors", "visitors_per_month"])),
            ] {
                if let Some(min) = number(&input[requested]) {
                    if actual.is_none_or(|n| n < min) { score -= 1.0; }
                }
            }

            for (requested, aliases) in [
                ("include_domain", &["free_domain"][..]),
                ("cdn", &["cdn", "free_cdn", "cloudflare_cdn"][..]),
                ("security", &["security", "firewall", "malware_scanning", "ddos_protection"][..]),
                ("free_ssl", &["free_ssl", "free_ssl_certificate"][..]),
            ] {
                if input[requested].as_bool() == Some(true) && !enabled(f, aliases) {
                    score -= 1.0;
                }
            }

            if let Some(days) = number(&input["backup"]) {
                if !enabled(f, &["backup", "backups"]) {
                    let interval = if enabled(f, &["daily_backups", "automated_daily_backups"]) {
                        Some(1.0)
                    } else {
                        number(&f["backup_interval_days"])
                            .or_else(|| number(&f["backup_interval_hours"]).map(|h| h / 24.0))
                            .or_else(|| number(&f["backup"]))
                            .or_else(|| number(&f["backups"]))
                    };
                    if interval.is_none_or(|n| n > days) { score -= 1.0; }
                }
            }
            let Some(prices) = plan["prices"].as_array() else { continue };
            for row in prices {
                let Some(tenure) = row["tenure"].as_u64() else { continue};

                if tenure != tenure_required {
                    continue;
                }

                let Some(price) = number(&row[price_key]) else {
                    continue;
                };

                let mut offer_score = score;
                if price > target { offer_score -= 2.0; }

                let renewal = plan["renewal_price"].as_array().and_then(|rows| {
                    rows.iter()
                        .filter(|r| r["tenure"].as_u64() == Some(tenure_required))
                        .find_map(|r| number(&r[price_key]))
                });

                if matches!(frustration, "high renewal close" | "high renewal cost")
                    && renewal.is_none_or(|r| r > price * 1.5)
                {
                    offer_score -= 1.0;
                }
                if matches!(priority, "future growth" | "future_growth") {
                    offer_score -= match renewal {
                        Some(r) if r <= price * 1.1 => 0.0,
                        _ => 1.0,
                    };
                }

                let candidate = Offer {
                    provider: name,
                    source_plan: plan,
                    plan: plan["plan_name"].as_str().unwrap_or("Unnamed plan"),
                    tenure, price, renewal, score: offer_score, unlimited,
                    cpu: cpu.unwrap_or(0.0), ram: ram.unwrap_or(0.0),
                    storage: storage.unwrap_or(0.0), nvme,
                };
                if let Some(i) = best.iter().position(|o| o.provider.eq_ignore_ascii_case(name)) {
                    if compare(&candidate, &best[i]).is_ge() { continue; }
                    best.remove(i);
                } else if best.len() == 4 {
                    if compare(&candidate, &best[3]).is_ge() { continue; }
                    best.pop();
                }
                let i = best.partition_point(|o| compare(o, &candidate).is_lt());
                best.insert(i, candidate);
            }
        }
    });

    Ok(best.into_iter().map(|o| json!({
        "provider_name": o.provider,
        "plan": o.source_plan,
        "score": o.score.max(0.0),
        "tenure": o.tenure,
        "currency": currency,
        "monthly_price": o.price,
        "monthly_renewal_price": o.renewal
    })).collect())
}

fn main() -> Result<(), Box<dyn Error>> {
    let input = json!({
        "type": "webhosting",
        "ram": 2,
        "storage": 250,
        "cpu_core": 4,
        // "website": 2,
        "tenure": 12,
        "currency": "usd",
        "price": 5.00,
        "priority": "fast",
        // "include_domain": true,
        "traffic": 5000,
        "frustration": "poor customer support",
        // "cdn": false,
        "experience": "beginner",
        // "backup": 7,
        // "security": true,
        // "free_ssl": true
    });
    
    let greenGeeksInput = json!({
        "type": "cloudhosting",
        "ram": 1,
        "storage": 25,
        "cpu_core": 1,
        "website": 5,
        "tenure": 12,
        "currency": "usd",
        "price": 3.00,
        "priority": "cost",
        "include_domain": true,
        // "traffic": 5000,
        "frustration": "poor customer support",
        "cdn": true,
        "experience": "beginner",
        "backup": 7,
        // "security": true,
        "free_ssl": true
    });


    let results = recommend(&greenGeeksInput)?;
    println!("{}", serde_json::to_string_pretty(&results)?);
    Ok(())
}
