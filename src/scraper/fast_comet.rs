
use std::collections::HashMap;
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

async fn direct_text(
    element: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    let value : serde_json::Value = element
        .evaluate(
            "el => [...el.childNodes]
                .filter(node => node.nodeType === Node.TEXT_NODE)
                .map(node => node.textContent)
                .join(' ')",
                None::<()>
        )
        .await?;

    Ok(clean(value.as_str().unwrap_or("").to_string()))
}

async fn cell_text(
    cell: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    if cell.locator(".label--tooltip").count().await? > 0 {
        direct_text(cell).await
    } else {
        Ok(clean(cell.inner_text().await?))
    }
}

async fn text_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Option<String>>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let mut values = Vec::new();

    for i in 0..elements.count().await? {
        values.push(clean(elements.nth(i as i32).inner_text().await?));
    }

    Ok(values)
}

async fn bool_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<bool>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let mut values = Vec::new();

    for i in 0..elements.count().await? {
        let value = clean(elements.nth(i as i32).inner_text().await?);

        let enabled = match value {
            Some(text) => !matches!(
                text.to_lowercase().as_str(),
                "no" | "false" | "-" | "—"
            ),
            None => true,
        };

        values.push(enabled);
    }

    Ok(values)
}

async fn table_row_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Map<String, Value>>, Box<dyn Error>> {
    let tables = page.locator(selector);
    let plan_count = page.locator(".plan").count().await?;

    let mut all_plans: Vec<Map<String, Value>> =
        (0..plan_count).map(|_| Map::new()).collect();

    for table_index in 0..tables.count().await? {
        let table = tables.nth(table_index as i32);
        let rows = table.locator("tr");

        for row_index in 0..rows.count().await? {
            let row = rows.nth(row_index as i32);

            let Some(key) = row.get_attribute("id").await? else {
                continue;
            };

            let cells = row.locator(":scope > td");
            let cell_count = cells.count().await?;

            if cell_count <= 1 {
                continue;
            }

            let mut values = Vec::new();

            for cell_index in 1..cell_count {
                let cell = cells.nth(cell_index as i32);

                let check = cell.locator("i.i-check").count().await? > 0;
                let cross = cell.locator("i.i-cross").count().await? > 0;

                let value = if check {
                    json!(true)
                } else if cross {
                    json!(false)
                } else {
                    match cell_text(&cell).await? {
                        Some(text) => json!(text),
                        None => Value::Null,
                    }
                };

                values.push(value);
            }

            for plan_index in 0..plan_count.min(values.len()) {
                all_plans[plan_index].insert(
                    key.clone(),
                    values[plan_index].clone(),
                );
            }
        }
    }

    Ok(all_plans)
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

            for plan_index in 0..plans.len() {
                let features = values
                    .get(plan_index)
                    .cloned()
                    .map(Value::Object)
                    .unwrap_or_else(|| json!({}));

                plans[plan_index]["features"] = features;
            }

            continue;
        }

        if field == "free_ssl" || field == "free_domain" {
            let values = bool_values(page, selector).await?;

            for plan_index in 0..plans.len() {
                plans[plan_index][field] = values
                    .get(plan_index)
                    .copied()
                    .map(Value::Bool)
                    .unwrap_or(Value::Null);
            }

            continue;
        }

        let values = text_values(page, selector).await?;

        for plan_index in 0..plans.len() {
            plans[plan_index][field] = values
                .get(plan_index)
                .cloned()
                .flatten()
                .map(Value::String)
                .unwrap_or(Value::Null);
        }
    }

    Ok(plans)
}