import json

with open("webhosting.json", "r", encoding="utf-8") as file:
    providers = json.load(file)

with open("provider_plans.txt", "w", encoding="utf-8") as file:
    for provider in providers:
        name = provider.get("provider_name") or provider.get("provider", "Unknown provider")

        file.write(f"{name}\n")

        for plan in provider.get("plans", []):
            plan_name = plan.get("plan_name", "Unnamed plan")
            file.write(f"    - {plan_name}\n")

        file.write("\n")

print("Provider plans exported successfully.")