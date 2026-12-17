"""Recheck frozen prompts and rescore recorded verdicts offline. No provider calls."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys

here = Path(__file__).resolve().parent
trial = json.loads((here / "subscription-trial.json").read_text())
cases = json.loads(subprocess.check_output([sys.executable, "-I", here / "verifier_cases.py"]))
faulty = {1, 5, 6, 8, 10, 11, 13, 14, 16, 19}
assert sorted(sum(trial["batches"], [])) == list(range(1, 21))
assert len(trial["runs"]) == 12

for provider in ("codex", "claude"):
    for version in ("before", "after"):
        seconds, tokens, correct = 0.0, 0, 0
        errors = []
        for batch, ids in enumerate(trial["batches"], 1):
            key = version + str(batch)
            row, = [r for r in trial["runs"] if r["provider"] == provider and r["case"] == key]
            snippets = [f"{i}. {cases[i-1]['goal']}\n{cases[i-1]['source']}" for i in ids]
            goal = trial["instruction"] + "\n\n" + "\n".join(snippets)
            prompt = goal + "\n\nBuild\n" + trial["suffixes"][key]
            assert hashlib.sha256(prompt.encode()).hexdigest() == row["prompt_sha256"]
            assert [answer["id"] for answer in row["answer"]] == ids
            for answer in row["answer"]:
                assert answer["verdict"] in ("BUG", "OK")
                if (answer["verdict"] == "BUG") == (answer["id"] in faulty):
                    correct += 1
                else:
                    errors.append(answer["id"])
            seconds += row["seconds"]
            usage = row["usage"]
            if provider == "codex":
                tokens += usage["totalTokens"]
            else:
                tokens += sum(usage[k] for k in ("input_tokens", "cache_creation_input_tokens",
                                                  "cache_read_input_tokens", "output_tokens"))
        print(f"{provider} {version}: {correct}/20, errors {errors}, {seconds:.3f}s, {tokens} tokens")
