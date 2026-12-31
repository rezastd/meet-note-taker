#!/usr/bin/env python3
"""Render CodeBuddy SAST JSON output -> PR comment markdown + verdict file.

Usage: render_sast_report.py <codebuddy-raw.json> [verdict-out]
Stdout: markdown report. Verdict file (PASS/FAIL) goes to [verdict-out] if
given, else next to the input JSON (never cwd-relative: callers may run with
an arbitrary cwd, e.g. inside the SAST workflow's $RUNNER_TEMP dir).
Two verdicts are written next to each other:
- check verdict (codebuddy-verdict.txt): FAIL (blocks merge) ONLY when a
  CRITICAL finding exists. A model FAIL on HIGH/MEDIUM/LOW alone must not
  block merges.
- model verdict (codebuddy-model-verdict.txt): the model's own verdict.
  The auto-fix job triggers on THIS — any model FAIL, CRITICAL or not,
  gets a fix attempt; the re-scan decides.
Degraded scans (unparseable / no structured verdict) fail CLOSED: both
verdicts FAIL. A crashed scan must never read as a clean PASS.
"""
import json
import re
import sys
from pathlib import Path

SEV_ORDER = {"CRITICAL": 0, "HIGH": 1, "MEDIUM": 2, "LOW": 3}
EMOJI = {"CRITICAL": "🔴", "HIGH": "🟠", "MEDIUM": "🟡", "LOW": "🔵"}


def extract_structured(raw) -> dict | None:
    # --output-format json emits a LIST of messages; the verdict lives in the
    # final item's structured_output (or result). Accept dict or list.
    items = raw if isinstance(raw, list) else [raw]
    candidates = list(reversed(items)) + items
    for item in candidates:
        if not isinstance(item, dict):
            continue
        for key in ("structured_output", "structuredOutput", "result"):
            val = item.get(key)
            if isinstance(val, dict):
                return val
            if isinstance(val, str):
                try:
                    parsed = json.loads(val)
                    if isinstance(parsed, dict):
                        return parsed
                except json.JSONDecodeError:
                    continue
    return None


def main() -> int:
    path = Path(sys.argv[1] if len(sys.argv) > 1 else "codebuddy-raw.json")
    verdict_path = Path(sys.argv[2]) if len(sys.argv) > 2 else path.with_name("codebuddy-verdict.txt")
    model_path = verdict_path.with_name("codebuddy-model-verdict.txt")
    verdict = "FAIL"
    lines: list[str] = []
    lines.append("## 🛡️ CodeBuddy SAST\n")
    try:
        raw = json.loads(path.read_text())
    except Exception as exc:  # unreadable/empty output: report, don't crash silently
        lines.append(f"⚠️ Could not parse CodeBuddy output ({exc}). See the `codebuddy-sast` artifact (`codebuddy-raw.json`, `codebuddy-stderr.log`).")
        verdict_path.write_text("FAIL\n")
        model_path.write_text("FAIL\n")
        print("\n".join(lines))
        return 0

    data = extract_structured(raw)
    if data is None:
        # raw may be a LIST of messages (the usual --output-format json
        # shape); pull display text from the last dict item that has any.
        text = ""
        if isinstance(raw, dict):
            text = raw.get("result") or raw.get("text") or ""
        elif isinstance(raw, list):
            for item in reversed(raw):
                if isinstance(item, dict) and (item.get("result") or item.get("text")):
                    text = item.get("result") or item.get("text")
                    break
            if not text:
                text = str(raw)
        else:
            text = str(raw)
        lines.append("⚠️ CodeBuddy returned no structured verdict. Raw result:\n")
        lines.append(f"```\n{str(text)[:4000]}\n```")
        verdict_path.write_text("FAIL\n")
        model_path.write_text("FAIL\n")
        print("\n".join(lines))
        return 0

    findings = sorted(data.get("findings") or [], key=lambda f: SEV_ORDER.get(f.get("severity", "LOW"), 9))
    critical = [f for f in findings if f.get("severity") == "CRITICAL"]
    # Policy: the CHECK fails ONLY on CRITICAL (merge gate). The MODEL
    # verdict drives auto-fix: any model FAIL — CRITICAL or not — must
    # trigger a fix attempt, so findings below CRITICAL still get cleaned
    # up rather than lingering forever behind a green check.
    verdict = "FAIL" if critical else "PASS"
    model_verdict = (data.get("verdict") or "").upper()
    # A summary admitting the diff was never inspected (tools denied /
    # diff inaccessible) is a degraded scan, not a clean review: force
    # BOTH verdicts FAIL so it cannot read as a silent pass, and skip the
    # derivation below (which would re-PASS an empty-findings FAIL).
    summary_text = (data.get("summary") or "")
    degraded = bool(re.search(
        r"could not be performed|were all denied|inaccessible|no assessment was possible|unable to (review|read|inspect|access)|permission policy|tools? (were|was) denied|diff (was )?(not|never) (read|inspected|reviewed|accessed)",
        summary_text, re.I))
    if not degraded:
        if model_verdict not in ("PASS", "FAIL") or (model_verdict == "FAIL" and not findings):
            # Missing/garbage model verdict, or FAIL with nothing to fix:
            # derive it — findings present = FAIL. An empty-findings FAIL must
            # never reach an auto-fix path (none here: scanner-only workflow).
            model_verdict = "FAIL" if findings else "PASS"
    else:
        verdict = "FAIL"
        model_verdict = "FAIL"

    icon = "❌" if verdict == "FAIL" else "✅"
    counts = {s: sum(1 for f in findings if f.get("severity") == s) for s in SEV_ORDER}
    tally = ", ".join(f"{s} {counts[s]}" for s in SEV_ORDER if counts[s]) or "no findings"
    # Show model verdict when it disagrees with the blocking verdict so the
    # reader sees both: e.g. model FAIL (MEDIUM only) -> check PASS.
    display = verdict
    if model_verdict and model_verdict != verdict:
        display = f"{model_verdict} (check: {verdict})"
    lines.append(f"**Verdict: {icon} {display}** — {tally}")
    if data.get("summary"):
        lines.append(f"\n{data['summary']}\n")

    if not findings:
        lines.append("\nNo security findings in the changed code.\n")
    else:
        for f in findings:
            sev = f.get("severity", "LOW")
            loc = f.get("file", "?")
            if f.get("line"):
                loc += f":{f['line']}"
            cwe = f" ({f['cwe']})" if f.get("cwe") else ""
            lines.append(f"\n### {EMOJI.get(sev, '⚪')} {sev} — {f.get('title', 'Untitled')}{cwe}")
            lines.append(f"`{loc}`")
            if f.get("explanation"):
                lines.append(f"\n{f['explanation']}")
            if f.get("fix"):
                lines.append(f"\n**Fix:** {f['fix']}")

    lines.append("\n---\n_AI-assisted review (CodeBuddy headless). Verify findings before acting; CRITICAL blocks merge, any FAIL triggers auto-fix._")
    verdict_path.write_text(verdict + "\n")
    model_path.write_text(model_verdict + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
