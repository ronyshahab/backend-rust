
use std::collections::HashMap;
use std::error::Error;

use playwright_rs::Page;
use serde_json::{Map, Value, json};

fn clean(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn html_unescape(input: &str) -> String {
    input
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

async fn get_bind_data(
    card: &playwright_rs::Locator,
) -> Result<Map<String, Value>, Box<dyn Error>> {
    let Some(raw) = card.get_attribute("bind").await? else {
        return Ok(Map::new());
    };

    let decoded = html_unescape(&raw);

    match serde_json::from_str::<Value>(&decoded) {
        Ok(Value::Object(data)) => Ok(data),
        _ => Ok(Map::new()),
    }
}

fn extract_plan_name(data: &Map<String, Value>) -> Option<String> {
    data.get("title")
        .and_then(Value::as_str)
        .and_then(clean)
}

fn extract_price(text: &str) -> Option<String> {
    extract_price_pattern(text, "/month")
}

fn extract_old_price(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let start = lower.find("was ")?;
    let remaining = text[start + 4..].trim_start();

    extract_currency_amount(remaining)
}

fn extract_renewal_price(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let start = lower.find("then ")?;
    let remaining = text[start + 5..].trim_start();

    let price = extract_currency_amount(remaining)?;
    let after_price = remaining
        .trim_start_matches(|c: char| {
            c.is_ascii_digit()
                || matches!(c, '$' | '€' | '£' | '₹' | '.' | ',' | ' ')
        })
        .trim_start();

    if after_price.to_lowercase().starts_with("/mo") {
        Some(format!("{price}/mo"))
    } else {
        None
    }
}

fn extract_price_pattern(text: &str, suffix: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let suffix_pos = lower.find(suffix)?;
    let before_suffix = text[..suffix_pos].trim_end();

    let start = before_suffix
        .char_indices()
        .rev()
        .find(|(_, c)| matches!(c, '$' | '€' | '£' | '₹'))
        .map(|(i, _)| i)?;

    let price = before_suffix[start..]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>();

    if price.len() > 1
        && price[1..]
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
    {
        Some(price)
    } else {
        None
    }
}

fn extract_currency_amount(text: &str) -> Option<String> {
    let start = text
        .char_indices()
        .find(|(_, c)| matches!(c, '$' | '€' | '£' | '₹'))
        .map(|(i, _)| i)?;

    let amount: String = text[start..]
        .chars()
        .take_while(|c| {
            c.is_ascii_digit()
                || matches!(c, '$' | '€' | '£' | '₹' | '.' | ',' | ' ')
        })
        .filter(|c| !c.is_whitespace())
        .collect();

    if amount.len() > 1 {
        Some(amount)
    } else {
        None
    }
}

fn parse_feature(label: &str, included: bool) -> Option<(String, Value)> {
    let label = clean(label)?;

    if !included {
        let key = label
            .replace("~~", "");

        return Some((clean(&key)?, json!(false)));
    }

    let mut values = Vec::new();
    let mut key = String::new();
    let mut inside_bold = false;
    let mut chars = label.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '*' && chars.peek() == Some(&'*') {
            chars.next();
            inside_bold = !inside_bold;
            continue;
        }

        if inside_bold {
            values.push(ch);
        } else {
            key.push(ch);
        }
    }

    let key = clean(&key)
        .map(|value| value.trim_matches(|c| matches!(c, ' ' | ',' | ':' | '-')).to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| label.clone());

    let value = if values.is_empty() {
        json!(true)
    } else {
        json!(clean(&values.iter().collect::<String>()).unwrap_or_default())
    };

    Some((key, value))
}

fn extract_features(data: &Map<String, Value>) -> Map<String, Value> {
    let mut features = Map::new();

    let Some(feature_list) = data.get("features").and_then(Value::as_array) else {
        return features;
    };

    for feature in feature_list {
        let Some(feature) = feature.as_object() else {
            continue;
        };

        let Some(label) = feature.get("label").and_then(Value::as_str) else {
            continue;
        };

        let included = feature
            .get("included")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if let Some((key, value)) = parse_feature(label, included) {
            features.insert(key, value);
        }
    }

    features
}

pub async fn extract(
    page: &Page,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let cards = page.locator("upm-widget[as='PlanCard']");
    let mut plans = Vec::new();

    for i in 0..cards.count().await? {
        let card = cards.nth(i as i32);
        let data = get_bind_data(&card).await?;

        let plan_name = extract_plan_name(&data);

        let card_text = card.inner_text().await?;
        let card_text = clean(&card_text).unwrap_or_default();

        plans.push(json!({
            "plan_name": plan_name,
            "price": extract_price(&card_text),
            "old_price": extract_old_price(&card_text),
            "renewal_price": extract_renewal_price(&card_text),
            "features": extract_features(&data)
        }));
    }

    Ok(plans)
}