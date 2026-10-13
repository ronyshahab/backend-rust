use playwright_rs::Page;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::error::Error;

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
    let result: serde_json::Value = element
        .evaluate(
            r#"el => [...el.childNodes]
                .filter(node => node.nodeType === Node.TEXT_NODE)
                .map(node => node.textContent)
                .join(" ")"#,
                None::<()>
            )
        .await?;

    Ok(clean(&result.to_string()))
}

async fn cell_text(
    cell: &playwright_rs::Locator,
) -> Result<Option<String>, Box<dyn Error>> {
    if cell.locator(".label--tooltip").count().await? > 0 {
        return direct_text(cell).await;
    }

    let text = cell.inner_text().await?;
    Ok(clean(&text))
}

async fn text_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Option<String>>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let count = elements.count().await?;
    let mut values = Vec::new();

    for i in 0..count {
        let text = elements.nth(i as i32).inner_text().await?;
        values.push(clean(&text));
    }

    Ok(values)
}

async fn bool_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let elements = page.locator(selector);
    let count = elements.count().await?;
    let mut values = Vec::new();

    for i in 0..count {
        let text = elements.nth(i as i32).inner_text().await?;
        let cleaned = clean(&text);

        let value = match cleaned {
            Some(text) => {
                !matches!(
                    text.to_lowercase().as_str(),
                    "no" | "false" | "-" | "—"
                )
            }
            None => true,
        };

        values.push(json!(value));
    }

    Ok(values)
}

async fn table_row_values(
    page: &Page,
    selector: &str,
) -> Result<Vec<Value>, Box<dyn Error>> {
    let tables = page.locator(selector);
    let table_count = tables.count().await?;
    let plan_count = 4;

    let mut all_plans: Vec<Value> = (0..plan_count)
        .map(|_| json!({}))
        .collect();

    for table_index in 0..table_count {
        let table = tables.nth(table_index as i32);
        let rows = table.locator("tr");
        let row_count = rows.count().await?;

        for row_index in 0..row_count {
            let row = rows.nth(row_index as i32);
            let cells = row.locator(":scope > td");
            let cell_count = cells.count().await?;

            if cell_count <= 1 {
                continue;
            }

            let Some(key) = cell_text(&cells.nth(0)).await? else {
                continue;
            };

            let mut values = Vec::new();

            for cell_index in 1..cell_count {
                let cell = cells.nth(cell_index as i32);

                let check_icon = cell.locator(".ico-circle-inclide");
                let cross_icon = cell.locator(".ico-circle-none");

                let value = if check_icon.count().await? > 0 {
                    json!(true)
                } else if cross_icon.count().await? > 0 {
                    json!(false)
                } else {
                    cell_text(&cell)
                        .await?
                        .map(|text| json!(text))
                        .unwrap_or(Value::Null)
                };

                values.push(value);
            }

            for plan_index in 0..plan_count.min(values.len()) {
                all_plans[plan_index][&key] = values[plan_index].clone();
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
            let mut plan = Map::new();
            plan.insert(
                "plan_name".to_string(),
                name.as_ref()
                    .map(|name| json!(name))
                    .unwrap_or(Value::Null),
            );
            Value::Object(plan)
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

        let values = if field == "free_ssl" || field == "free_domain" {
            bool_values(page, selector).await?
        } else {
            text_values(page, selector)
                .await?
                .into_iter()
                .map(|value| value.map(|v| json!(v)).unwrap_or(Value::Null))
                .collect()
        };

        for (index, plan) in plans.iter_mut().enumerate() {
            plan[field] = values
                .get(index)
                .cloned()
                .unwrap_or(Value::Null);
        }
    }

    Ok(plans)
}