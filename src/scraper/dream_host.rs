
use std::collections::HashMap;
use std::error::Error;
use std::time::Duration;

use playwright_rs::{Locator, Page};
use serde_json::{json, Map, Value};
use tokio::time::sleep;

fn clean(text: String) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

async fn text(locator: &playwright_rs::Locator) -> Result<Option<String>, Box<dyn Error + Send + Sync>> {
    Ok(clean(locator.inner_text().await?))
}

async fn extract_price(
    card: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error + Send + Sync>> {
    let price = card.locator("[data-icu-price-usd]");

    if price.count().await? == 0 {
        return Ok(None);
    }

    Ok(clean(
        price.first().get_attribute("data-icu-price-usd").await?
            .unwrap_or_default(),
    ))
}

async fn extract_renewal_price(
    card: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error + Send + Sync>> {
    let content = card.inner_text().await?;
    let lower = content.to_lowercase();

    let Some(start) = lower.find("auto-renews") else {
        return Ok(None);
    };

    let remaining = &content[start..];
    let lower_remaining = remaining.to_lowercase();

    let Some(at) = lower_remaining.find(" at ") else {
        return Ok(None);
    };

    let after_at = remaining[at + 4..].trim_start();

    if !after_at.starts_with('$') {
        return Ok(None);
    }

    let price: String = after_at
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '$' || *c == '.' || *c == ',')
        .collect();

    Ok(clean(price))
}

async fn extract_features(
    card: &playwright_rs::Locator,
) -> Result<Map<String, Value>, Box<dyn Error + Send + Sync>> {
    let mut features = Map::new();
    let lists = card.locator("ul");

    if lists.count().await? == 0 {
        return Ok(features);
    }

    let items = lists.first().locator(":scope > li");

    for i in 0..items.count().await? {
        let item = items.nth(i as i32);
        let Some(feature_text) = text(&item).await? else {
            continue;
        };

        if feature_text.eq_ignore_ascii_case("view more") {
            continue;
        }

        let checks = item.locator("i.fa-check").count().await? > 0;
        let crosses = item.locator("i.fa-times").count().await? > 0;

        let value = if checks {
            json!(true)
        } else if crosses {
            json!(false)
        } else {
            json!(feature_text)
        };

        features.insert(feature_text, value);
    }

    Ok(features)
}

async fn extract_common_features(
    page: &Page,
    card: &playwright_rs::Locator,
) -> Result<Map<String, Value>, Box<dyn Error + Send + Sync>> {
    let mut features = Map::new();
    let button = card.locator("button[aria-controls^='collapsible-panel-']");

    if button.count().await? == 0 {
        return Ok(features);
    }

    let button = button.first();
    let expanded = button
        .get_attribute("aria-expanded")
        .await?
        .unwrap_or_default();

    if expanded != "true" {
        button.click(None).await?;
        sleep(Duration::from_millis(500)).await;
    }

    // Re-query after the page updates.
    let button = card.locator("button[aria-controls^='collapsible-panel-']");

    if button.count().await? == 0 {
        return Ok(features);
    }

    let panel_id = button
        .first()
        .get_attribute("aria-controls")
        .await?;

    let Some(panel_id) = panel_id else {
        return Ok(features);
    };

    let panel = page.locator(&format!("#{panel_id}"));

    if panel.count().await? == 0 {
        return Ok(features);
    }

    let items = panel.locator("li");

    for i in 0..items.count().await? {
        let item = items.nth(i as i32);
        let label = item.locator(
            "button[aria-label='View more info'] span.font-medium",
        );

        if label.count().await? == 0 {
            continue;
        }

        let Some(feature_text) = text(&label.first()).await? else {
            continue;
        };

        let checks = item.locator("i.fa-check").count().await? > 0;
        let crosses = item.locator("i.fa-times").count().await? > 0;

        let value = if checks {
            json!(true)
        } else if crosses {
            json!(false)
        } else {
            json!(feature_text)
        };

        features.insert(feature_text, value);
    }

    Ok(features)
}

async fn get_plan_names(page: &Page) -> Result<Vec<String>, Box<dyn Error + Send + Sync>> {
    let cards = page.locator("[id$='-plan-card']");
    let mut names = Vec::new();

    for i in 0..cards.count().await? {
        let card = cards.nth(i as i32);
        let name = card.locator("span.text-3xl");

        if name.count().await? == 0 {
            continue;
        }

        if let Some(name) = text(&name.first()).await? {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }

    if names.is_empty() {
        return Err("No DreamHost plan cards found".into());
    }

    Ok(names)
}

async fn get_tenures(page: &Page) -> Result<Vec<String>, Box<dyn Error + Send + Sync>> {
    let button = page.locator("button[aria-haspopup='listbox']");

    if button.count().await? == 0 {
        return Ok(Vec::new());
    }

    button.first().click(None).await?;
    sleep(Duration::from_millis(300)).await;

    let options = page.locator("[role='option']");
    let mut tenures = Vec::new();

    for i in 0..options.count().await? {
        let Some(mut value) = text(&options.nth(i as i32)).await? else {
            continue;
        };

        let lower = value.to_lowercase();

        if let Some(index) = lower.find(" on sale") {
            value.truncate(index);
        }

        value = value.trim().to_string();

        if !value.is_empty() && !tenures.contains(&value) {
            tenures.push(value);
        }
    }

    page.keyboard().press("Escape", None).await?;
    sleep(Duration::from_millis(300)).await;

    Ok(tenures)
}

async fn select_tenure(
    page: &Page,
    tenure: &str,
) -> Result<(), Box<dyn Error + Send + Sync>> {
    let button = page.locator("button[aria-haspopup='listbox']");
    button.first().click(None).await?;
    sleep(Duration::from_millis(300)).await;

    let options = page.locator("[role='option']");
    let mut target_index = None;

    for i in 0..options.count().await? {
        let Some(mut value) = text(&options.nth(i as i32)).await? else {
            continue;
        };

        let lower = value.to_lowercase();

        if let Some(index) = lower.find(" on sale") {
            value.truncate(index);
        }

        if value.trim().eq_ignore_ascii_case(tenure) {
            target_index = Some(i);
            break;
        }
    }

    let Some(index) = target_index else {
        page.keyboard().press("Escape", None).await?;
        return Err(format!("DreamHost tenure not found: {tenure}").into());
    };

    page.locator("[role='option']")
        .nth(index as i32)
        .click(None)
        .await?;

    sleep(Duration::from_millis(700)).await;

    Ok(())
}

async fn find_plan_card(
    page: &Page,
    plan_name: &str,
) -> Result<Option<Locator>, Box<dyn Error + Send + Sync>> {
    let cards = page.locator("[id$='-plan-card']");

    for i in 0..cards.count().await? {
        let card = cards.nth(i as i32);
        let name = card.locator("span.text-3xl");

        if name.count().await? == 0 {
            continue;
        }

        if text(&name.first()).await?.as_deref() == Some(plan_name) {
            return Ok(Some(card));
        }
    }

    Ok(None)
}

async fn collect_prices(
    page: &Page,
    plan_names: &[String],
    tenures: &[String],
) -> Result<HashMap<String, Vec<Value>>, Box<dyn Error + Send + Sync>> {
    let mut prices: HashMap<String, Vec<Value>> = plan_names
        .iter()
        .map(|name| (name.clone(), Vec::new()))
        .collect();

    for tenure in tenures {
        select_tenure(page, tenure).await?;

        // Re-query plan cards after each React re-render.
        for plan_name in plan_names {
            let price = if let Some(card) = find_plan_card(page, plan_name).await? {
                extract_price(&card).await?
            } else {
                None
            };

            prices
                .entry(plan_name.clone())
                .or_default()
                .push(json!({
                    "tenure": tenure,
                    "price": price
                }));
        }
    }

    Ok(prices)
}

pub async fn extract(
    page: &Page
) -> Result<Vec<Value>, Box<dyn Error + Send + Sync>> {
    let plan_names = get_plan_names(page).await?;
    let tenures = get_tenures(page).await?;

    if tenures.is_empty() {
        return Err("No DreamHost subscription tenures found".into());
    }

    let prices = collect_prices(page, &plan_names, &tenures).await?;
    let mut plans = Vec::new();

    for plan_name in &plan_names {
        // Find cards again because selecting tenures can replace the DOM.
        let Some(card) = find_plan_card(page, plan_name).await? else {
            continue;
        };

        let mut features = extract_features(&card).await?;
        let common_features = extract_common_features(page, &card).await?;

        features.extend(common_features);

        let renewal_price = extract_renewal_price(&card).await?;

        plans.push(json!({
            "plan_name": plan_name,
            "price": prices.get(plan_name).cloned().unwrap_or_default(),
            "renewal_price": renewal_price,
            "features": features
        }));
    }

    Ok(plans)
}