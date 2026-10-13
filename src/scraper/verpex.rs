use playwright_rs::Page;
use serde_json::{json, Map, Value};
use std::error::Error;
use tokio::time::{sleep, Duration};

fn clean(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn html_unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

async fn get_bind_data(
    card: &playwright_rs::Locator,
) -> Result<Value, Box<dyn Error>> {
    let Some(raw) = card.get_attribute("bind").await? else {
        return Ok(json!({}));
    };

    let decoded = html_unescape(&raw);

    Ok(serde_json::from_str(&decoded).unwrap_or_else(|_| json!({})))
}

async fn card_is_loading(
    card: &playwright_rs::Locator,
) -> Result<bool, Box<dyn Error>> {
    Ok(card.locator("[role='status']").count().await? > 0)
}

async fn wait_for_card_loaded(
    card: &playwright_rs::Locator,
    timeout_ms: u64,
) -> Result<bool, Box<dyn Error>> {
    let start = std::time::Instant::now();

    while start.elapsed().as_millis() < timeout_ms as u128 {
        if !card_is_loading(card).await? {
            return Ok(true);
        }

        sleep(Duration::from_millis(150)).await;
    }

    Ok(false)
}

async fn wait_for_all_cards_loaded(
    page: &Page,
    timeout_ms: u64,
) -> Result<bool, Box<dyn Error>> {
    let start = std::time::Instant::now();

    loop {
        let cards = page.locator("upm-widget[as='PlanCard_v2']");
        let count = cards.count().await?;
        let mut all_loaded = true;

        for i in 0..count {
            if card_is_loading(&cards.nth(i as i32)).await? {
                all_loaded = false;
                break;
            }
        }

        if all_loaded {
            return Ok(true);
        }

        if start.elapsed().as_millis() >= timeout_ms as u128 {
            return Ok(false);
        }

        sleep(Duration::from_millis(150)).await;
    }
}

async fn extract_plan_name(
    card: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    let data = get_bind_data(card).await?;

    Ok(data
        .get("title")
        .and_then(Value::as_str)
        .and_then(clean))
}

async fn extract_price(
    card: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    // The Python implementation intentionally returns None here.
    // Add the correct selector when the live price element is known.
    let _price = card.locator("span");

    Ok(None)
}

async fn extract_old_price(
    card: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    let element = card.locator("em.text-auto-50.text-sm.line-through");

    if element.count().await? == 0 {
        return Ok(None);
    }

    let text = element.first().inner_text().await?;
    let Some(text) = clean(&text) else {
        return Ok(None);
    };

    let bytes = text.as_bytes();

    for i in 0..bytes.len() {
        if matches!(bytes[i], b'\xA3' | b'\xE2' | b'\xE0') {
            let end = text[i..]
                .char_indices()
                .find(|(_, c)| {
                    !c.is_ascii_digit()
                        && !matches!(c, '$' | '€' | '£' | '₹' | ',' | '.' | ' ')
                })
                .map(|(offset, _)| i + offset)
                .unwrap_or(text.len());

            let amount = text[i..end].trim().replace(' ', "");

            if amount.len() > 1 {
                return Ok(Some(amount));
            }
        }

        if text[i..].starts_with('₹') {
            let start = i;
            let amount_start = start + '₹'.len_utf8();

            let end = text[amount_start..]
                .char_indices()
                .find(|(_, c)| !c.is_ascii_digit() && !matches!(c, ',' | '.' | ' '))
                .map(|(offset, _)| amount_start + offset)
                .unwrap_or(text.len());

            let amount = text[start..end].trim().replace(' ', "");

            if amount.len() > '₹'.len_utf8() {
                return Ok(Some(amount));
            }
        }
    }

    Ok(None)
}

async fn extract_renewal_price(
    card: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    let text = card.inner_text().await?;
    let Some(text) = clean(&text) else {
        return Ok(None);
    };

    let lower = text.to_lowercase();

    let Some(then_pos) = lower.find("then ") else {
        return Ok(None);
    };

    let remaining = &text[then_pos + 5..];
    let lower_remaining = remaining.to_lowercase();

    let Some(mo_pos) = lower_remaining.find("/mo") else {
        return Ok(None);
    };

    if !lower_remaining[mo_pos..].contains("on renewal") {
        return Ok(None);
    }

    let amount_text = remaining[..mo_pos].trim();

    let currency_pos = amount_text
        .char_indices()
        .find(|(_, c)| matches!(c, '$' | '€' | '£' | '₹'));

    let Some((currency_index, _)) = currency_pos else {
        return Ok(None);
    };

    let amount = amount_text[currency_index..].trim().replace(' ', "");

    if amount.len() <= amount_text[currency_index..]
        .chars()
        .next()
        .unwrap_or(' ')
        .len_utf8()
    {
        return Ok(None);
    }

    Ok(Some(format!("{}/mo", amount)))
}

async fn extract_features(
    card: &playwright_rs::Locator,
) -> Result<Value, Box<dyn Error>> {
    let data = get_bind_data(card).await?;
    let feature_list = data
        .get("features")
        .and_then(Value::as_array);

    let mut features = Map::new();

    if let Some(feature_list) = feature_list {
        for feature in feature_list {
            let Some(label) = feature
                .get("label")
                .and_then(Value::as_str)
                .and_then(clean)
            else {
                continue;
            };

            let value = match feature.get("included").and_then(Value::as_bool) {
                Some(true) => json!(true),
                Some(false) => json!(false),
                None => Value::Null,
            };

            features.insert(label, value);
        }
    }

    Ok(Value::Object(features))
}

async fn pricing_values(
    page: &Page,
    plan_count: usize,
) -> Result<Vec<Vec<Value>>, Box<dyn Error>> {
    let mut prices: Vec<Vec<Value>> =
        (0..plan_count).map(|_| Vec::new()).collect();

    let button_selector =
        "button";

    let buttons = page.locator(button_selector);
    let button_count = buttons.count().await?;
    let mut billing_options = Vec::new();

    for i in 0..button_count {
        let button = buttons.nth(i as i32);
        let name = button.inner_text().await?;
        let Some(name) = clean(&name) else {
            continue;
        };

        let lower = name.to_lowercase();

        if lower == "monthly"
            || lower == "12 months - best value"
            || lower == "36 months"
        {
            billing_options.push(name);
        }
    }

    for tenure in billing_options {
        let buttons = page.locator(button_selector);
        let count = buttons.count().await?;
        let mut selected = false;

        for i in 0..count {
            let button = buttons.nth(i as i32);
            let name = button.inner_text().await?;

            if clean(&name).as_deref() == Some(tenure.as_str()) {
                if button.click(None).await.is_ok() {
                    selected = true;
                }
                break;
            }
        }

        if !selected {
            continue;
        }

        sleep(Duration::from_millis(150)).await;
        let _ = wait_for_all_cards_loaded(page, 8000).await?;

        let cards = page.locator("upm-widget[as='PlanCard_v2']");
        let current_count = cards.count().await?;

        for plan_index in 0..plan_count.min(current_count) {
            let card = cards.nth(plan_index as i32);
            let _ = wait_for_card_loaded(&card, 5000).await?;
            let price = extract_price(&card).await?;

            prices[plan_index].push(json!({
                "tenure": tenure,
                "price": price
            }));
        }
    }

    Ok(prices)
}

pub async fn extract(
    page: &Page,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let cards = page.locator("upm-widget[as='PlanCard_v2']");
    let plan_count = cards.count().await?;

    if plan_count == 0 {
        return Ok(Vec::new());
    }

    let _ = wait_for_all_cards_loaded(page, 8000).await?;

    let mut static_info = Vec::new();

    for i in 0..plan_count {
        let cards = page.locator("upm-widget[as='PlanCard_v2']");
        let card = cards.nth(i as i32);

        static_info.push(json!({
            "plan_name": extract_plan_name(&card).await?,
            "old_price": extract_old_price(&card).await?,
            "renewal_price": extract_renewal_price(&card).await?,
            "features": extract_features(&card).await?
        }));
    }

    let pricing = pricing_values(page, plan_count).await?;
    let mut plans = Vec::new();

    for i in 0..plan_count {
        let info = &static_info[i];

        plans.push(json!({
            "plan_name": info["plan_name"],
            "price": pricing.get(i).cloned().unwrap_or_default(),
            "old_price": info["old_price"],
            "renewal_price": info["renewal_price"],
            "features": info["features"]
        }));
    }

    Ok(plans)
}