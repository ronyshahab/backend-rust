use serde_json::{json, Value};
use std::{error::Error, fs::File, io::BufReader, path:: PathBuf};


// let input = {
//     type: "webhosting",
//     ram : 2,
//     storage: 250,
//     cpu_core: 4,
//     website: 2,
//     price: 20,
//     currency: "usd",
//     priority: "cost",
//     include_domain : true,
//     traffic: 5000,
//     frustration: "poor customer support",
//     cdn: false,
//     experience: "beginner",
//     backup: 7,
//     security: true,
//     free_ssl: true,
// }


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

fn minimum_penalty(actual: Option<f64>, required: f64) -> f64 {
    match actual {
        Some(n) if n >= required => 0.0,
        Some(n) if n >= required * 0.8 => 0.5,
        _ => 1.0,
    }
}

fn maximum_penalty(actual: Option<f64>, target: f64, near_factor: f64) -> f64 {
    match actual {
        Some(n) if n <= target => 0.0,
        Some(n) if n <= target * near_factor => 0.5,
        _ => 1.0,
    }
}

fn collect_providers<'a>(data: &'a Value, providers: &mut Vec<&'a Value>) {
    match data {
        Value::Array(items) => {
            for item in items {
                collect_providers(item, providers);
            }
        }
        Value::Object(_) if data["plans"].is_array() => providers.push(data),
        _ => {}
    }
}

#[derive(Clone)]
struct Offer<'a> {
    provider: &'a str,
    plan: &'a str,
    tenure: u64,
    price: f64,
    renewal: Option<f64>,
    score: f64,
    unlimited: usize,
}

fn recommend(input: &Value) -> Result<Vec<Value>, Box<dyn Error>> {
    let kind = input["type"].as_str().ok_or("Missing hosting type")?;
    let path = provider_file(kind).ok_or("Unsupported hosting type")?;
    let file = std::fs::File::open(&path).map_err(|err| format!("Could not open {}: {err}", path.display()))?;
    let currency = input["currency"].as_str().unwrap_or("usd").to_lowercase();
    let price_key = match currency.as_str() {
        "usd" => "price",
        "inr" => "price_inr",
        "eur" => "price_eur",
        "gbp" => "price_gbp",
        _ => return Err("Unsupported currency".into()),
    };

    let data: Value = serde_json::from_reader(BufReader::new(File::open(path)?))?;
    let mut providers = Vec::new();
    collect_providers(&data, &mut providers);

    let priority = input["priority"].as_str().unwrap_or("");
    let frustration = input["frustration"].as_str().unwrap_or("");
    let mut groups = Vec::new();

    let ram_required = number(&input["ram"]);
    let storage_required = number(&input["storage"]);
    let cpu_required = number(&input["cpu_core"]).or_else(|| number(&input["cpu_cores"]));
    let tenure_required = input["tenure"].as_u64().ok_or("Missing tenure")?;
    
    let maximum_price = number(&input["price"]).ok_or("Missing price")?*1.15;
    
    // let price_range = match input.get("price") {
    // Some(value) => {
    //     let target = number(value)
    //         .ok_or("price must be a non-negative monthly amount")?;
    //     Some((target * 0.50)..=(target * 1.10))
    // }
    // None => None,
// }; 

    for provider in providers {
        let name = provider["provider_name"].as_str()
            .or_else(|| provider["provider"].as_str())
            .unwrap_or("Unknown provider");

        for plan in provider["plans"].as_array().unwrap() {
            if plan["type"].as_str() != Some(kind) {
                continue;
            }

            let f = &plan["features"];
            let ram = capacity(f, &["ram"]);
            let storage = capacity(f, &["storage"]);
            let cpu = capacity(f, &["cpu_cores"]);
            let bandwidth = capacity(f, &["bandwidth"]);
            // let required_cpu = number(&input["cpu_core"])
            //     .or_else(|| number(&input["cpu_cores"]));
            // let requested_tenure = input["tenure"].as_u64().ok_or("Missing tenure")?;
            // let hard_limits = [
            //     (ram, number(&input["ram"])),
            //     (storage, number(&input["storage"])),
            //     (cpu, required_cpu),
            // ];

            // print!("Hard limits for plan {}: {:?}", plan["plan_name"].as_str().unwrap_or("Unnamed plan"), hard_limits);
            // if hard_limits.iter().any(|&(actual, required)| {
            //     required.is_some_and(|min| actual.is_none_or(|n| n < min))
            // }) {
            //     continue;
            // }

            // handle price

            let mut offers = Vec::new();
            let mut score = 10.0;
            let unlimited = [ram, storage, bandwidth].iter()
                .filter(|&&n| n == Some(f64::INFINITY)).count();

            let Some(prices) = plan["prices"].as_array() else { continue };
            for row in prices {
                let Some(tenure) = row["tenure"].as_u64() else { continue};

                if tenure != tenure_required {
                    continue;
                }

                let Some(price) = number(&row[price_key]) else {
                    continue;
                };

                if price > maximum_price {
                    continue;
                }

                // if let Some(range) = &price_range {
                //     if !range.contains(&price) {
                //         continue;
                //     }
                // }
                let renewal = plan["renewal_price"].as_array().and_then(|rows| {
                    rows.iter()
                        .filter(|r| r["tenure"].as_u64() == Some(tenure_required))
                        .find_map(|r| number(&r[price_key]))
                });

                if matches!(frustration, "high renewal close" | "high renewal cost")
                    && renewal.is_none_or(|r| r > price * 1.5)
                {
                    continue;
                }

                let mut offer_score = score;
                if matches!(priority, "future growth" | "future_growth") {
                    offer_score -= match renewal {
                        Some(r) if r <= price * 1.1 => 0.0,
                        Some(r) if r <= price * 1.5 => 0.5,
                        _ => 1.0,
                    };
                }

                offers.push(Offer {
                    provider: name,
                    plan: plan["plan_name"].as_str().unwrap_or("Unnamed plan"),
                    tenure, price, renewal, score: offer_score, unlimited,
                });
            }

            for offer in offers.iter() {
                print!("\n Offer for plan {}: Tenure: {}, Price: {}, Renewal: {:?}, Score: {}, Unlimited: {}", offer.plan, offer.tenure, offer.price, offer.renewal, offer.score, offer.unlimited);
            }



            if ram < ram_required || storage < storage_required || cpu < cpu_required {
                // print!("Plan name {} does not meet the required resources: RAM: {:?}, Storage: {:?}, CPU: {:?}", plan["plan_name"].as_str().unwrap_or("Unnamed plan"), ram, storage, cpu);
                continue;
            }

            print!("\n Plan name {} meets the required resources: RAM: {:?}, Storage: {:?}, CPU: {:?}", plan["plan_name"].as_str().unwrap_or("Unnamed plan"), ram, storage, cpu);


            if matches!(frustration, "slow website" | "value slow website") {
                let ram_type = f["ram_type"].as_str().unwrap_or("").to_uppercase();
                let disk = f["storage_type"].as_str().unwrap_or("").to_uppercase();
                if ram_type.contains("DDR4") || !disk.contains("NVME") {
                    continue;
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
                    score -= minimum_penalty(actual, min);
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
                    score -= maximum_penalty(interval, days, 1.2);
                }
            }

            

            
            if !offers.is_empty() {
                groups.push(offers);
            }
        }
    }

    let cost_target = number(&input["price"]).or_else(|| {
        groups.iter().flatten().map(|o| o.price).min_by(f64::total_cmp)
    });

    let compare = |a: &Offer, b: &Offer| {
        b.score.total_cmp(&a.score)
            .then_with(|| {
                if priority == "cost" {
                    a.price.total_cmp(&b.price)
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

    let mut best = Vec::new();
    for mut offers in groups {
        for offer in &mut offers {
            if priority == "cost" {
                if let Some(target) = cost_target {
                    offer.score -= maximum_penalty(Some(offer.price), target, 1.1);
                }
            }
            offer.score = offer.score.max(0.0);
        }
        if let Some(winner) = offers.into_iter().min_by(compare) {
            best.push(winner);
        }
    }
    best.sort_by(compare);

    Ok(best.into_iter().take(10).map(|o| json!({
        "provider_name": o.provider,
        "plan_name": o.plan,
        "score": o.score,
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
        "website": 2,
        "tenure": 12,
        "currency": "usd",
        "price": 20.00,
        "priority": "cost",
        "include_domain": true,
        "traffic": 5000,
        "frustration": "poor customer support",
        "cdn": false,
        "experience": "beginner",
        "backup": 7,
        "security": true,
        "free_ssl": true
    });

    let input2 = json!({
        "type": "webhosting",
        "ram": 2,
        "storage": 250,
        "cpu_core": 4,
        "website": 2,
        "tenure": 12,
        "currency": "usd",
        "price": 20.00,
        "priority": "cost",
        "frustration": "poor customer support",
    });

    let results = recommend(&input)?;
    println!("{}", serde_json::to_string_pretty(&results)?);
    Ok(())
}