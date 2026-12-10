"""Score the answers of a saved run again, with the checks as they are now.

    uv run python -m evals.rescore evals/results/<date>-<model>.json

No model is called: the saved replies and proposed shots are the answers. The files are
rewritten, and say that they were rescored and what the first scoring counted. It only
works while the cases are the ones the run used.
"""

import json
import sys
from datetime import date
from pathlib import Path

from evals.cases import CASES, EvalCase
from evals.harness import Outcome, build_dataset
from evals.run_evals import (
    _git_commit,
    control_flow,
    metadata,
    render_markdown,
    summarize,
)


def rescore(path: Path) -> dict:
    saved = json.loads(path.read_text())
    meta = saved["meta"]
    now = metadata(meta["model"], CASES)
    if now["dataset_sha"] != meta["dataset_sha"]:
        raise SystemExit("the cases changed since that run: run the model again")
    unanswered = saved["control_flow"]["unanswered"]
    answers = {
        row["case"]: Outcome(
            row["status"],
            row["reply"],
            row["proposals"],
            row["seconds"] or 0.0,
            unanswered.get(row["case"], "").partition(" ")[2],
        )
        for row in saved["cases"]
    }

    def task(case: EvalCase) -> Outcome:
        return answers[case.name]

    report = build_dataset(CASES).evaluate_sync(
        task, name=meta["model"], max_concurrency=1, progress=False
    )
    summary = summarize(report)
    before = meta.get("passed_at_first_scoring") or {
        name: group["passed"] for name, group in saved["summary"]["groups"].items()
    }
    meta["passed_at_first_scoring"] = before
    meta["rescored"] = (
        f"{date.today().isoformat()} with the checks of {_git_commit()}, no new model "
        f"calls; cases fully passed at the first scoring: {before}"
    )
    flow = control_flow(report, fake=saved["control_flow"]["latency_median_s"] is None)
    failed = {name: list(found) for name, found in summary["failures"].items()}
    for row in saved["cases"]:
        row["failed_checks"] = failed.get(row["case"], [])
    payload = {**saved, "meta": meta, "control_flow": flow, "summary": summary}
    path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n")
    path.with_suffix(".md").write_text(render_markdown(meta, summary, flow))
    return summary


def main(argv: list[str] | None = None) -> int:
    for name in sys.argv[1:] if argv is None else argv:
        summary = rescore(Path(name))
        print(name, {k: v["passed"] for k, v in summary["groups"].items()})
    return 0


if __name__ == "__main__":
    sys.exit(main())
