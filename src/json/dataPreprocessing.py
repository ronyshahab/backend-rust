import argparse
import json
import sys
from pathlib import Path


def scan_features(directory: Path) -> tuple[set[str], set[str], int]:
    all_keys = set()
    string_keys = set()
    skipped_files = 0

    for path in sorted(directory.rglob("*.json")):
        if not path.is_file():
            continue

        try:
            with path.open(encoding="utf-8-sig") as file:
                data = json.load(file)
        except (OSError, UnicodeError, json.JSONDecodeError) as error:
            print(f"Skipped {path}: {error}", file=sys.stderr)
            skipped_files += 1
            continue

        providers = data if isinstance(data, list) else [data]
        for provider in providers:
            if not isinstance(provider, dict):
                continue

            plans = provider.get("plans")
            if not isinstance(plans, list):
                continue

            for plan in plans:
                if not isinstance(plan, dict):
                    continue

                features = plan.get("features")
                if not isinstance(features, dict):
                    continue

                all_keys.update(features)
                string_keys.update(
                    key for key, value in features.items()
                    if isinstance(value, str)
                )

    return all_keys, string_keys, skipped_files


def main() -> None:
    parser = argparse.ArgumentParser(
        description="List unique feature keys from hosting plan JSON files."
    )
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()

    if not args.directory.is_dir():
        parser.error(f"Directory not found: {args.directory}")

    all_keys, string_keys, skipped_files = scan_features(args.directory)

    output_path = Path("feature_keys.txt")

    lines = [
        f"All unique feature keys ({len(all_keys)})",
        *sorted(all_keys),
        "",
        f"Feature keys with string values ({len(string_keys)})",
        *sorted(string_keys),
    ]

    output_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"Report written to {output_path.resolve()}")

    if skipped_files:
        sys.exit(1)


main()