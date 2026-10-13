use std::collections::HashMap;
use std::error::Error;
use std::time::Duration;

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

async fn direct_text(
    element: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    let value: serde_json::Value = element
        .evaluate(
            r#"el => [...el.childNodes]
                .filter(node => node.nodeType === Node.TEXT_NODE)
                .map(node => node.textContent)
                .join(' ')"#,
            None::<()>,
        )
        .await?;

    Ok(clean(value.as_str().unwrap_or("").to_string()))
}

async fn cell_text(
    cell: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    if cell.locator(".label--tooltip").count().await? > 0 {
        return direct_text(cell).await;
    }

    Ok(clean(cell.inner_text().await?))
}

async fn text_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Option<String>>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let count = elements.count().await?;
    let mut values = Vec::with_capacity(count);

    for i in 0..count {
        values.push(clean(
            elements.nth(i as i32).inner_text().await?,
        ));
    }

    Ok(values)
}

async fn bool_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<bool>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let count = elements.count().await?;
    let mut values = Vec::with_capacity(count);

    for i in 0..count {
        let text = clean(
            elements.nth(i as i32).inner_text().await?,
        );

        let value = match text {
            Some(text) => !matches!(
                text.to_lowercase().as_str(),
                "no" | "false" | "-" | "—"
            ),
            None => true,
        };

        values.push(value);
    }

    Ok(values)
}

async fn table_row_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let key_cells = page.locator(
        ".plan__column--empty .plan__body .plan__cell",
    );

    let key_count = key_cells.count().await?;
    let mut keys = Vec::with_capacity(key_count);

    for i in 0..key_count {
        if let Some(key) = direct_text(&key_cells.nth(i as i32)).await? {
            keys.push(key);
        }
    }

    let plan_columns = page.locator(".swiper-slide .plan__column");
    let plan_count = plan_columns.count().await?;
    let mut all_plans = Vec::with_capacity(plan_count);

    for plan_index in 0..plan_count {
        let plan = plan_columns.nth(plan_index as i32);
        let title = plan.locator(".plan__title");

        let plan_name = if title.count().await? > 0 {
            json!(clean(title.inner_text().await?))
        } else {
            Value::Null
        };

        let value_cells = plan.locator(".plan__body > .plan__cell");
        let value_count = value_cells.count().await?;
        let mut features = Map::new();

        for (key_index, key) in keys.iter().enumerate() {
            if key_index >= value_count {
                break;
            }

            let cell = value_cells.nth(key_index as i32);
            let paths = cell.locator("i path");

            let value = if paths.count().await? > 0 {
                let stroke = paths.nth(0).get_attribute("stroke").await?;

                match stroke.as_deref() {
                    Some("#009A64") => json!(true),
                    Some("#B7B7B7") => json!(false),
                    _ => json!(cell_text(&cell).await?),
                }
            } else {
                json!(cell_text(&cell).await?)
            };

            features.insert(key.clone(), value);
        }

        all_plans.push(json!({
            "plan_name": plan_name,
            "features": features
        }));
    }

    let _ = selector;

    Ok(all_plans)
}

async fn pricing_values(
    page: &Page,
    _selector: &str,
    plan_count: usize,
) -> Result<Vec<Vec<Value>>, Box<dyn Error>> {
    let cards = page.locator(".package__body");
    let tenure_buttons = page.locator("[data-change-pricing]");
    let tenure_count = tenure_buttons.count().await?;

    let mut all_plans: Vec<Vec<Value>> =
        vec![Vec::new(); plan_count];

    for i in 0..tenure_count {
        let button = page
            .locator("[data-change-pricing]")
            .nth(i as i32);

        let tenure = clean(button.inner_text().await?)
            .unwrap_or_default()
            .to_lowercase();

        button.click(None).await?;

        tokio::time::sleep(Duration::from_millis(500)).await;

        let card_count = cards.count().await?;

        for plan_index in 0..plan_count {
            let price = if plan_index < card_count {
                let price_element = cards
                    .nth(plan_index as i32)
                    .locator(".pricing__price .price");

                if price_element.count().await? > 0 {
                    clean(price_element.inner_text().await?)
                } else {
                    None
                }
            } else {
                None
            };

            all_plans[plan_index].push(json!({
                "tenure": tenure,
                "price": price
            }));
        }
    }

    Ok(all_plans)
}

pub async fn extract(
    page: &Page,
    field_mapping: &HashMap<String, String>,
) -> Result<Vec<Value>, Box<dyn Error>> {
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
            json!({
                "plan_name": name
            })
        })
        .collect();

    for (field, selector) in field_mapping {
        if field == "plan_name" {
            continue;
        }

        if field == "price" {
            let values = pricing_values(page, selector, plans.len()).await?;

            for (i, plan) in plans.iter_mut().enumerate() {
                plan["price"] = values
                    .get(i)
                    .map(|prices| json!(prices))
                    .unwrap_or_else(|| json!([]));
            }

            continue;
        }

        if field == "features" {
            let values = table_row_values(page, selector).await?;

            for (i, plan) in plans.iter_mut().enumerate() {
                plan["features"] = values
                    .get(i)
                    .and_then(|value| value.get("features"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
            }

            continue;
        }

        if field == "free_ssl" || field == "free_domain" {
            let values = bool_values(page, selector).await?;

            for (i, plan) in plans.iter_mut().enumerate() {
                plan[field] = values
                    .get(i)
                    .map(|value| json!(value))
                    .unwrap_or(Value::Null);
            }

            continue;
        }

        let values = text_values(page, selector).await?;

        for (i, plan) in plans.iter_mut().enumerate() {
            plan[field] = values
                .get(i)
                .map(|value| json!(value))
                .unwrap_or(Value::Null);
        }
    }

    Ok(plans)
}