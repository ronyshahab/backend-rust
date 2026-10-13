use std::error::Error;

use playwright_rs::Page;
use serde_json::{json, Map, Value};

fn clean(text: String) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

async fn extract_pricing(
    card: &playwright_rs::Locator,
) -> Result<Value, Box<dyn Error>> {
    let price_element = card.locator(".service-price");

    if price_element.count().await? == 0 {
        return Ok(Value::Null);
    }

    async fn first_text(
        card: &playwright_rs::Locator,
        selector: &str,
    ) -> Result<String, Box<dyn Error>> {
        let element = card.locator(selector);

        if element.count().await? == 0 {
            return Ok(String::new());
        }

        Ok(clean(element.first().inner_text().await?).unwrap_or_default())
    }

    let currency = first_text(card, ".service-price .currency").await?;
    let amount = first_text(card, ".service-price .amount").await?;
    let term = first_text(card, ".service-price .term").await?;

    let price = if amount.is_empty() {
        Value::Null
    } else {
        json!(format!("{currency}{amount}"))
    };

    Ok(json!({
        "tenure": clean(term),
        "price": price
    }))
}

async fn extract_features(
    card: &playwright_rs::Locator,
) -> Result<Map<String, Value>, Box<dyn Error>> {
    let mut features = Map::new();
    let items = card.locator(".service-resource-list li");

    for i in 0..items.count().await? {
        let item = items.nth(i as i32);
        let key_element = item.locator("strong");
        let value_element = item.locator("span");

        if key_element.count().await? == 0
            || value_element.count().await? == 0
        {
            continue;
        }

        let Some(key) = clean(key_element.first().inner_text().await?) else {
            continue;
        };

        let value = clean(value_element.first().inner_text().await?)
            .map(Value::String)
            .unwrap_or(Value::Null);

        features.insert(key, value);
    }

    Ok(features)
}

pub async fn extract(
    page: &Page,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let cards = page.locator(
        ".service-plan-grid .service-pricing-card",
    );

    let mut plans = Vec::new();

    for i in 0..cards.count().await? {
        let card = cards.nth(i as i32);
        let name = card.locator("h3");

        if name.count().await? == 0 {
            continue;
        }

        let Some(plan_name) = clean(name.first().inner_text().await?) else {
            continue;
        };

        let pricing = extract_pricing(&card).await?;
        let features = extract_features(&card).await?;

        plans.push(json!({
            "plan_name": plan_name,
            "price": [pricing],
            "features": features
        }));
    }

    Ok(plans)
}