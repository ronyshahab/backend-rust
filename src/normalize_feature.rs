
use serde_json::{Map, Value};


fn flatten_object(value: &Value, result: &mut Map<String, Value>) {
    if let Some(object) = value.as_object() {
        for (key, value) in object {
            if value.is_object() {
                flatten_object(value, result);
            } else {
                result.insert(key.clone(), value.clone());
            }
        }
    }
}

fn parse_numeric_string(input: &str) -> Option<Value> {
    let cleaned: String = input
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();

    if cleaned.is_empty() {
        return None;
    }

    if let Ok(number) = cleaned.parse::<i64>() {
        return Some(Value::Number(number.into()));
    }

    if let Ok(number) = cleaned.parse::<f64>() {
        return serde_json::Number::from_f64(number)
            .map(Value::Number);
    }

    None
}

pub fn normalize_features(plan: &mut Value) {
    let Some(features) = plan.get("features") else {
        return;
    };

    let mut flattened = Map::new();
    flatten_object(features, &mut flattened);

    

    plan["features"] = Value::Object(flattened);

    normalize_embedded_features(plan);

    let Some(features) = plan["features"].as_object() else {
        return;
    };

    let mut flattened = features.clone();

    let keys: Vec<String> = flattened.keys().cloned().collect();


    

    for key in keys {
        let normalized_key = match key.to_lowercase().as_str() {
            "cpu-cores" | "cpu cores" | "cores" | "vcpu" | "cpu" | "vcpu cores" | "vcpu core" | "\"cpu & ram\"" => "cpu",

            "ram" | "memory" | "physical memory" | "ram memory" | "virtual memory" => "ram",

            "disk space" | "disk storage" | "web space" | "storage"
            | "gb storage" | "ssd-storage" | "storage space"
            | "nvme ssd storage" | "nvme disk space"  => "storage",

            "data transfer" | "monthly traffic" | "bandwidth"  => "bandwidth",

            "Websites" | "websites" | "number of websites" | "websites hosted" | "number of supported websites"  => "websites",

            "Databases" | "databases" | "number of databases" => "databases",

            "Daily backups" | "daily backups" | "backup" | "backups" | "free daily backups" | "premium daily backups" | "weekly backups" | "site backups" | "no backups" => "backups",

            "Free CDN" | "free cdn" | "cdn" => "cdn",

            "WordPress" | "wordpress" | "wp" | "free wordpress migration tool" | "cms scripts 1-click setup (wordpress, joomla!, drupal etc.)" | "\"ai wordpress \"" | "1-click wordpress installation" => "wordpress",

            "Web Apps" | "web apps" | "web applications" => "web_apps",

            "Unlimited free SSL" | "unlimited free ssl" | "ssl" | "free ssl certificates" | "ssl certificates" => "ssl",

            "AI tools" | "ai tools" | "ai" => "ai_tools",

            "Inodes" | "inodes" | "inode limit" | "max files (inodes)" | "traffic" => "inodes",

            "Email Accounts" | "email accounts" | "email" | "email addresses" | "\" email migration\"" => "email_accounts",

            "Free Domain" | "free domain" | "domain" |"addon domains" | "unlimited parked domains" |"domain name" | "hosted domains" => "free_domain",

            "Control Panel" | "control panel" | "cpanel" | "plesk" => "control_panel",


            _ => continue,
        };

        if key != normalized_key {
            if let Some(value) = flattened.remove(&key) {
                flattened.entry(normalized_key.to_string()).or_insert(value);
            }
        }
    }

    plan["features"] = Value::Object(flattened);

    normalize_values(plan);
    normalize_prices(plan);
    
}


pub fn normalize_values(plan: &mut Value) {
    let Some(features) = plan
        .get_mut("features")
        .and_then(Value::as_object_mut)
    else {
        return;
    };

    for (key, value) in features.iter_mut() {
        *value = normalize_value(key, value);
    }
}


fn normalize_value(key: &str, value: &Value) -> Value {
    let text = match value {
        Value::String(s) => s.trim().to_lowercase(),
        Value::Number(_) => return value.clone(),
        _ => return value.clone(),
    };

    if let Some(number) = parse_numeric_string(&text) {
        return number;
    }

    match key {
        "cpu" => {
            let number = text
                .split_whitespace()
                .find_map(|part| part.parse::<f64>().ok());

            number
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        }

        "ram" | "storage" => {
            let number = text
                .split_whitespace()
                .find_map(|part| part.parse::<f64>().ok());

            let Some(number) = number else {
                return Value::Null;
            };

            let gb = if text.contains("tb") {
                number * 1024.0
            } else if text.contains("mb") {
                number / 1024.0
            } else {
                number
            };

            serde_json::Number::from_f64(gb)
                .map(Value::Number)
                .unwrap_or(Value::Null)
        }

        "bandwidth" => {
            if text.contains("unlimited")
                || text.contains("unmetered")
            {
                Value::Null
            } else {
                value.clone()
            }
        }

        "websites" => {
            if text.contains("unlimited") {
                Value::Bool(true)
            } else if let Some(number) = text
                .split_whitespace()
                .find_map(|part| part.parse::<u64>().ok())
            {
                Value::Number(number.into())
            } else {
                Value::Bool(false)
            }
        }

        "free_ssl" => {
            if text.contains("unlimited")
                || text.contains("free")
            {
                Value::Bool(true)
            } else {
                Value::Bool(false)
            }
        }

        _ => value.clone(),
    }
}




pub fn normalize_prices(plan: &mut Value) {
    let Some(prices) = plan
        .get_mut("price")
        .and_then(Value::as_array_mut)
    else {
        println!("No price array found for plan: {:?}", plan["plan_name"]);
        return;
    };

    for entry in prices {
        let Some(object) = entry.as_object_mut() else {
            continue;
        };

        // Normalize tenure
        if let Some(tenure) = object.get_mut("tenure") {
            if let Some(value) = tenure.as_str() {
                let months = match value.to_lowercase().as_str() {
                    "monthly"   => 1,
                    "per month 2" => 2,
                    "annually" | "annual" | "yearly" | "12 months - best value" | "12 months" | "1 year" => 12,
                    "biennially" | "biennial" | "24 months" | "2 years" => 24,
                    "triennially" | "triennial" | "36 months" | "3 years" => 36,
                    "quadrennially" | "quadrennial" | "48 months" | "4 years" => 48,
                    _ => continue,
                };

                *tenure = Value::Number(months.into());
            }
        }

        // Normalize price
        if let Some(price) = object.get_mut("price") {
            if let Some(value) = price.as_str() {
                let normalized = value
                    .replace("/mo", "")
                    .replace("/month", "")
                    .split_whitespace()
                    .collect::<String>();

                *price = Value::String(normalized);
            }
        }
    }
}


fn extract_leading_number(key: &str) -> Option<(f64, String)> {
    let key = key.trim();

    let end = key
        .char_indices()
        .take_while(|(_, ch)| ch.is_ascii_digit() || *ch == '.')
        .map(|(i, ch)| i + ch.len_utf8())
        .last()?;

    let number = key[..end].parse::<f64>().ok()?;
    let remainder = key[end..].trim().to_lowercase();

    Some((number, remainder))
}


fn normalize_embedded_features(plan: &mut Value) {
    let Some(features) = plan
        .get_mut("features")
        .and_then(Value::as_object_mut)
    else {
        return;
    };

    let mut normalized = Map::new();

    for (key, value) in features.iter() {
        if let Some((feature, normalized_value)) =
            normalize_embedded_key(key, value)
        {
            normalized.entry(feature).or_insert(normalized_value);
        } else {
            normalized.entry(key.clone()).or_insert(value.clone());
        }
    }

    *features = normalized;
}



fn normalize_embedded_key(
    key: &str,
    original_value: &Value,
) -> Option<(String, Value)> {
    let lower = key.to_lowercase();
    let trimmed = lower.trim();

    if original_value != &Value::Bool(true) {
        return None;
    }
    // Match meaningful phrases, ignoring extra descriptive text.
    if trimmed.contains("free domain") || trimmed.contains("domain name") {
        return Some(("free_domain".to_string(), Value::Bool(true)));
    }

    if trimmed.contains("daily") && trimmed.contains("backup")
        || trimmed.contains("weekly") && trimmed.contains("backup")
        || trimmed.contains("backup")
    {
        return Some(("backups".to_string(), Value::Bool(true)));
    }

    if trimmed.contains("unmetered") || trimmed.contains("unlimited") {
        if trimmed.contains("bandwidth") || trimmed.contains("traffic") {
            return Some(("bandwidth".to_string(), Value::Bool(true)));
        }
    }

    // Extract the number at the start, e.g. "25 Websites".
    let (number, remainder) = extract_leading_number(key)?;

    let feature = if remainder.contains("website") {
        "websites"
    } else if remainder.contains("monthly visits") || remainder.contains("visits") {
        "monthly_visits"
    } else if remainder.contains("cpu")
        || remainder.contains("vcpu")
        || remainder.contains("core")
    {
        "cpu"
    } else if remainder.contains("ram") || remainder.contains("memory") {
        "ram"
    } else if remainder.contains("ssd")
        || remainder.contains("nvme")
        || remainder.contains("disk")
        || remainder.contains("storage")
        || remainder.contains("space")
    {
        "storage"
    } else if remainder.contains("bandwidth")
        || remainder.contains("traffic")
        || remainder.contains("data transfer")
    {
        "bandwidth"
    } 
        else if remainder.contains("inodes") || remainder.contains("files") {
        "inodes"
    } 
    else if remainder.contains("email") || remainder.contains("email accounts") {
        "email_accounts"
    } else if remainder.contains("databases") {
        "databases"
    } else if remainder.contains("ssl") || remainder.contains("certificates") {
        "free_ssl"
    } else if remainder.contains("cdn") {
        "cdn"
    }
    else {
        return None;
    };

    let normalized_number = if matches!(feature, "ram" | "storage" | "bandwidth") {
        if lower.contains("tb") {
            number * 1024.0
        } else if lower.contains("mb") {
            number / 1024.0
        } else {
            number
        }
    } else if feature == "monthly_visits" || feature == "inodes"  && lower.contains('k') {
        
        if lower.contains('k') {
            number * 1000.0
        } else if lower.contains('m') {
            number * 1_000_000.0
        } else if lower.contains('b') {
            number * 1_000_000_000.0
        } else {
            number
        }
    } else {
        number
    };

    let value = serde_json::Number::from_f64(normalized_number)
        .map(Value::Number)?;

    // Existing true means the key itself describes the value.
    let value = if original_value == &Value::Bool(true) {
        value
    } else {
        original_value.clone()
    };

    Some((feature.to_string(), value))
}


