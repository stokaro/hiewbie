#!/usr/bin/env python3
"""Ask a real model about each case and score the answers. This can cost money and sends the corpus to the model.

    evaluate.py --name my-run --program -- claude -p
    evaluate.py --name my-run --api anthropic --model NAME --key-variable ANTHROPIC_API_KEY

Each request and each answer goes to results/NAME.json. The score counts what a program can check. Whether a
text is true and useful needs a reader: README.md has the questions.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import time

from ask import Answer, Api, Executable, Failed, prompt
from context import STRATEGIES, Recording, collect
from explain import URLS

HERE = Path(__file__).resolve().parent


def score(answer: Answer, case: dict) -> dict:
    facts = {}
    for name, place in case["facts"].items():
        end = place["offset"] + place["length"]
        facts[name] = any(place["offset"] <= offset < end for s in answer.statements for offset in s.places)
    return {
        "cited": sum(facts.values()), "facts": len(facts), "not_cited": [name for name, cited in facts.items() if not cited],
        "made_up_addresses": sum(s.wrong_places for s in answer.statements),
        "unproven_facts": sum(not answer.proven(s) for s in answer.statements),
        "says_what_is_missing": any(s.kind == "missing" for s in answer.statements) if case["unknown"] else None,
    }


def evaluate(backend: Executable | Api, strategies: list[str], limit: int) -> list[dict]:
    cases = json.loads((HERE / "corpus/cases.json").read_text())
    records = []
    for name, case in cases.items():
        source = Recording(HERE / f"corpus/{name.split('/')[0]}.session.json")
        for strategy in strategies:
            if len(records) >= limit:
                return records
            context = collect(source, case["cursor"], strategy)
            request = prompt(context, "Explain what this code is doing here.")
            record = {"case": name, "strategy": strategy, "request": request}
            started = time.monotonic()
            try:
                record["answer"] = backend.ask(request)
                record["score"] = score(Answer.read(record["answer"], context), case)
            except Failed as error:
                record["failed"] = str(error)
            record["seconds"] = round(time.monotonic() - started, 1)
            records.append(record)
    return records


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--name", required=True)
    parser.add_argument("--strategy", action="append", choices=STRATEGIES)
    parser.add_argument("--limit", type=int, default=1000, help="the largest number of requests")
    way = parser.add_mutually_exclusive_group(required=True)
    way.add_argument("--program", action="store_true")
    way.add_argument("--api", choices=URLS)
    parser.add_argument("--url")
    parser.add_argument("--model")
    parser.add_argument("--key-variable")
    parser.add_argument("command", nargs="*")
    arguments = parser.parse_args()
    backend = Executable(arguments.command) if arguments.program else Api(
        arguments.api, arguments.url or URLS[arguments.api], arguments.model or "", arguments.key_variable)
    strategies = arguments.strategy or ["window", "function", "combined", "auto"]
    records = evaluate(backend, strategies, arguments.limit)
    (HERE / f"results/{arguments.name}.json").write_text(json.dumps(
        {"backend": backend.describe(), "date": time.strftime("%Y-%m-%d"), "records": records}, indent=1) + "\n")
    print("| Strategy | Answers | Facts with a right place | Made-up addresses | Facts without proof | Says what is missing |\n"
          "| --- | --- | --- | --- | --- | --- |")
    for strategy in strategies:
        mine = [record for record in records if record["strategy"] == strategy]
        scores = [record["score"] for record in mine if "score" in record]
        unknown = [s["says_what_is_missing"] for s in scores if s["says_what_is_missing"] is not None]
        print(f"| `{strategy}` | {len(scores)} of {len(mine)} | {sum(s['cited'] for s in scores)} of {sum(s['facts'] for s in scores)} "
              f"| {sum(s['made_up_addresses'] for s in scores)} | {sum(s['unproven_facts'] for s in scores)} | {sum(unknown)} of {len(unknown)} |")


if __name__ == "__main__":
    main()
