use playwright_rs::Page;
use serde_json::{json, Value};
use std::collections::HashMap;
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

async fn text_values(page: &Page, selector: &str) -> Result<Vec<Option<String>>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let count = elements.count().await?;
    let mut values = Vec::new();

    for i in 0..count {
        let text = elements.nth(i as i32).inner_text().await?;
        values.push(clean(&text));
    }

    Ok(values)
}

async fn table_row_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let cards = page.locator(selector);
    let card_count = cards.count().await?;
    let mut all_features = Vec::new();

    let keys = [
        "storage",
        "cpu",
        "ram",
        "websites",
        "free_ssl",
        "default_hosting_features",
        "launch_features",
        "backups",
        "speed_reaper",
        "dynamic_caching",
        "malware_scan",
        "malware_removal",
        "waf_ip_firewall",
    ];

    for i in 0..card_count {
        let card = cards.nth(i as i32);
        let feature_items = card.locator(".plan-feature-text");
        let feature_count = feature_items.count().await?;
        let mut features = serde_json::Map::new();

        for j in 0..feature_count {
            let item = feature_items.nth(j as i32);
            let full_text = item.inner_text().await?;

            let Some(full_text) = clean(&full_text) else {
                continue;
            };

            let disabled = item.locator(
                ".plan-feature-icon.excluded .fa-times",
            );

            if disabled.count().await? > 0 {
                features.insert(full_text, json!(false));
                continue;
            }

            let enabled = item.locator(
                ".plan-feature-icon:not(.excluded) .fa-check",
            );

            if enabled.count().await? > 0 {
                features.insert(full_text, json!(true));
                continue;
            }

            if let Some(key) = keys.get(j) {
                features.insert(key.to_string(), json!(full_text));
            }
        }

        all_features.push(Value::Object(features));
    }

    Ok(all_features)
}

async fn pricing_values(
    page: &Page,
    selector: &str,
    n_plans: usize,
) -> Result<Vec<Vec<Value>>, Box<dyn Error>> {
    let cards = page.locator(".cart-hosting");
    let tenure_buttons = page.locator(".billing-term-container");
    let tenure_count = tenure_buttons.count().await?;

    let mut prices_per_plan: Vec<Vec<Value>> =
        (0..n_plans).map(|_| Vec::new()).collect();

    for tenure_index in 0..tenure_count {
        let buttons = page.locator(".billing-term-container");
        let button = buttons.nth(tenure_index as i32);

        let tenure = button.inner_text().await?;
        let tenure = clean(&tenure).unwrap_or_default();

        button.click(None).await?;
        sleep(Duration::from_millis(500)).await;

        let card_count = cards.count().await?;

        for plan_index in 0..n_plans {
            let mut price = Value::Null;

            if plan_index < card_count {
                let card = cards.nth(plan_index as i32);
                let price_element = card.locator(selector);

                if price_element.count().await? > 0 {
                    let text = price_element.inner_text().await?;
                    if let Some(text) = clean(&text) {
                        price = json!(text);
                    }
                }
            }

            prices_per_plan[plan_index].push(json!({
                "tenure": tenure,
                "price": price
            }));
        }
    }

    if tenure_count > 0 {
        let buttons = page.locator(".billing-term-container");
        buttons.nth(0).click(None).await?;
        sleep(Duration::from_millis(300)).await;
    }

    Ok(prices_per_plan)
}

pub async fn extract(
    page: &Page,
    field_mapping: &HashMap<String, String>,
) -> Result<Vec<Value>, Box<dyn Error>> {
    if field_mapping.is_empty() {
        return Ok(Vec::new());
    }

    let Some(plan_name_selector) = field_mapping.get("plan_name") else {
        return Ok(Vec::new());
    };

    let plan_names = text_values(page, plan_name_selector).await?;

    if plan_names.is_empty() {
        return Ok(Vec::new());
    }

    let mut plans: Vec<Value> = plan_names
        .iter()
        .map(|name| {
            json!({
                "plan_name": name
            })
        })
        .collect();

    for (field, selector) in field_mapping {
        if field == "plan_name" {
            continue;
        }

        if field == "features" {
            let values = table_row_values(page, selector).await?;

            for (index, plan) in plans.iter_mut().enumerate() {
                plan["features"] = values
                    .get(index)
                    .cloned()
                    .unwrap_or_else(|| json!({}));
            }

            continue;
        }

        let values = text_values(page, selector).await?;

        for (index, plan) in plans.iter_mut().enumerate() {
            plan[field] = values
                .get(index)
                .cloned()
                .unwrap_or(Value::Null);
        }
    }

    Ok(plans)
}