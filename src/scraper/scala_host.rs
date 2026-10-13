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

async fn direct_text(
    element: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    let text: serde_json::Value = element
        .evaluate(
            r#"el => [...el.childNodes]
                .filter(node => node.nodeType === Node.TEXT_NODE)
                .map(node => node.textContent)
                .join(" ")"#,
                None::<()>
        )
        .await?;

    Ok(clean(&text.to_string()))
}

async fn extract_feature(
    item: &playwright_rs::Locator,
) -> Result<(Option<String>, Option<Value>), Box<dyn Error>> {
    let span = item.locator(":scope > span");

    if span.count().await? == 0 {
        return Ok((None, None));
    }

    let full_text = span.inner_text().await?;
    let Some(full_text) = clean(&full_text) else {
        return Ok((None, None));
    };

    let bolds = span.locator(":scope > b");
    let bold_count = bolds.count().await?;

    if bold_count == 0 {
        return Ok((Some(full_text), Some(json!(true))));
    }

    let mut values = Vec::new();

    for i in 0..bold_count {
        let value = bolds.nth(i as i32).inner_text().await?;

        if let Some(value) = clean(&value) {
            values.push(value);
        }
    }

    let key: serde_json::Value = span
        .evaluate(
            r#"el => {
                const clone = el.cloneNode(true);
                clone.querySelectorAll("b, .label").forEach(el => el.remove());
                return clone.textContent;
            }"#,
            None::<()>
        )
        .await?;

    let key = clean(&key.to_string());

    if bold_count > 1 {
        if let Some(key) = key {
            return Ok((Some(key), Some(json!(values.join(" ")))));
        }

        return Ok((Some(full_text), Some(json!(true))));
    }

    let value = values.first().cloned();

    if let Some(mut key) = key {
        key = key.trim_start_matches(['&', ' ']).trim().to_string();

        if !key.is_empty() {
            return Ok((Some(key), value.map(|v| json!(v))));
        }
    }

    Ok((value, Some(json!(true))))
}

async fn extract_features(
    plan: &playwright_rs::Locator,
) -> Result<Value, Box<dyn Error>> {
    let items = plan.locator(".list-small li, .list-collapse li");
    let count = items.count().await?;
    let mut features = Map::new();

    for i in 0..count {
        let item = items.nth(i as i32);
        let (key, value) = extract_feature(&item).await?;

        if let (Some(key), Some(value)) = (key, value) {
            features.insert(key, value);
        }
    }

    Ok(Value::Object(features))
}

async fn pricing_values(
    plan: &playwright_rs::Locator,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let mut prices = Vec::new();
    let billing_buttons = plan.locator(".billing-cycle");
    let count = billing_buttons.count().await?;

    for i in 0..count {
        let buttons = plan.locator(".billing-cycle");
        let button = buttons.nth(i as i32);
        let months = button.get_attribute("data-months").await?;

        // Force-click to handle overlays that intercept pointer events.
        if button.click(None).await.is_err()  {
            continue;
        }

        sleep(Duration::from_millis(500)).await;

        let price_element = plan.locator(".priceval");
        let mut price = Value::Null;

        if price_element.count().await? > 0 {
            let text = price_element.first().inner_text().await?;

            if let Some(text) = clean(&text) {
                price = json!(text);
            }
        }

        let tenure = match months.as_deref() {
            Some("36") => "triennially",
            Some("12") => "annually",
            Some("1") => "monthly",
            Some(value) => value,
            None => "",
        };

        prices.push(json!({
            "tenure": tenure,
            "price": price
        }));
    }

    Ok(prices)
}

pub async fn extract(
    page: &Page,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let plans_locator = page.locator(".plan-container");
    let count = plans_locator.count().await?;
    let mut plans = Vec::new();

    for i in 0..count {
        let plan = plans_locator.nth(i as i32);

        let mut plan_data = json!({
            "plan_name": null,
            "price": [],
            "old_price": null,
            "renewal_price": null,
            "features": {}
        });

        let name_element = plan.locator(".plan-name");

        if name_element.count().await? > 0 {
            let name = name_element.first().inner_text().await?;
            plan_data["plan_name"] = clean(&name)
                .map(|v| json!(v))
                .unwrap_or(Value::Null);
        }

        plan_data["price"] = json!(pricing_values(&plan).await?);

        let old_price_element = plan.locator(
            ".old-price, .price-old, .package__price--old",
        );

        if old_price_element.count().await? > 0 {
            let text = old_price_element.first().inner_text().await?;
            plan_data["old_price"] = clean(&text)
                .map(|v| json!(v))
                .unwrap_or(Value::Null);
        }

        let renewal_element = plan.locator(
            ".renew, .renewal-price, .renewal",
        );

        if renewal_element.count().await? > 0 {
            let text = renewal_element.first().inner_text().await?;
            plan_data["renewal_price"] = clean(&text)
                .map(|v| json!(v))
                .unwrap_or(Value::Null);
        }

        plan_data["features"] = extract_features(&plan).await?;

        plans.push(plan_data);
    }

    Ok(plans)
}