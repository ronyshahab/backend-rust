use std::collections::HashMap;
use std::error::Error;

use playwright_rs::Page;
use serde_json::{json, Map, Value};

const KEYS: &[&str] = &[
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

fn clean(text: String) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

async fn text_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Option<String>>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let count = elements.count().await?;
    let mut values = Vec::with_capacity(count);

    for i in 0..count {
        let text = elements.nth(i as i32).inner_text().await?;
        values.push(clean(text));
    }

    Ok(values)
}

async fn bool_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Option<bool>>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let count = elements.count().await?;
    let mut values = Vec::with_capacity(count);

    for i in 0..count {
        let element = elements.nth(i as i32);

        let disabled = element
            .locator(".plan-feature-icon.excluded .fa-times");

        if disabled.count().await? > 0 {
            values.push(Some(false));
            continue;
        }

        let enabled = element
            .locator(".plan-feature-icon:not(.excluded) .fa-check");

        if enabled.count().await? > 0 {
            values.push(Some(true));
            continue;
        }

        let text = clean(element.inner_text().await?);

        values.push(text.map(|text| {
            !matches!(
                text.to_lowercase().as_str(),
                "no" | "false" | "-" | "—"
            )
        }));
    }

    Ok(values)
}

async fn table_row_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let cards = page.locator(selector);
    let card_count = cards.count().await?;
    let mut all_features = Vec::with_capacity(card_count);

    for i in 0..card_count {
        let card = cards.nth(i as i32);
        let items = card.locator(".plan-feature-text");
        let item_count = items.count().await?;
        let mut features = Map::new();

        for j in 0..item_count {
            let item = items.nth(j as i32);

            let Some(full_text) = clean(item.inner_text().await?) else {
                continue;
            };

            let disabled = item
                .locator(".plan-feature-icon.excluded .fa-times");

            if disabled.count().await? > 0 {
                features.insert(full_text, json!(false));
                continue;
            }

            let enabled = item
                .locator(".plan-feature-icon:not(.excluded) .fa-check");

            if enabled.count().await? > 0 {
                features.insert(full_text, json!(true));
                continue;
            }

            if let Some(key) = KEYS.get(j) {
                features.insert((*key).to_string(), json!(full_text));
            }
        }

        all_features.push(Value::Object(features));
    }

    Ok(all_features)
}

async fn pricing_values(
    page: &Page,
    selector: &str,
    plan_count: usize,
) -> Result<Vec<Vec<Value>>, Box<dyn Error>> {
    let cards = page.locator(".cart-hosting");
    let tenures = page.locator(".billing-term-container");
    let tenure_count = tenures.count().await?;

    let mut prices_per_plan: Vec<Vec<Value>> =
        vec![Vec::new(); plan_count];

    for tenure_index in 0..tenure_count {
        let tenure_button = page
            .locator(".billing-term-container")
            .nth(tenure_index as i32);

        let tenure = clean(tenure_button.inner_text().await?);

        tenure_button.click(None).await?;

        tokio::time::sleep(std::time::Duration::from_millis(500)).await;

        let card_count = cards.count().await?;

        for plan_index in 0..plan_count {
            let price = if plan_index < card_count {
                let price_element = cards
                    .nth(plan_index as i32)
                    .locator(selector);

                if price_element.count().await? > 0 {
                    clean(price_element.inner_text().await?)
                } else {
                    None
                }
            } else {
                None
            };

            prices_per_plan[plan_index].push(json!({
                "tenure": tenure,
                "price": price
            }));
        }
    }

    if tenure_count > 0 {
        page.locator(".billing-term-container")
            .nth(0)
            .click(None)
            .await?;

        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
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
        .into_iter()
        .map(|name| {
            let mut plan = Map::new();
            plan.insert("plan_name".to_string(), json!(name));
            Value::Object(plan)
        })
        .collect();

    for (field, selector) in field_mapping {
        if field == "plan_name" {
            continue;
        }

        if field == "price" {
            let values = pricing_values(page, selector, plans.len()).await?;

            for (index, plan) in plans.iter_mut().enumerate() {
                plan["price"] = values
                    .get(index)
                    .map(|prices| json!(prices))
                    .unwrap_or_else(|| json!([]));
            }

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

        if field == "free_ssl" || field == "free_domain" {
            let values = bool_values(page, selector).await?;

            for (index, plan) in plans.iter_mut().enumerate() {
                plan[field] = values
                    .get(index)
                    .map(|value| json!(value))
                    .unwrap_or(Value::Null);
            }

            continue;
        }

        let values = text_values(page, selector).await?;

        for (index, plan) in plans.iter_mut().enumerate() {
            plan[field] = values
                .get(index)
                .map(|value| json!(value))
                .unwrap_or(Value::Null);
        }
    }

    Ok(plans)
}