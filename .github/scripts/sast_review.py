#!/usr/bin/env python3
"""Automated PR SAST review powered by the Google Antigravity Python SDK.

Runs in strict read-only mode (no shell commands, no file writes) against a
git diff and writes structured JSON and Markdown reports suitable for posting
as a pull request comment in GitHub Actions.
"""

from __future__ import annotations

import argparse
import asyncio
import json
import os
import sys
from pathlib import Path
from typing import Literal

from google.antigravity import Agent, LocalAgentConfig, types
from google.antigravity.hooks import policy
from pydantic import BaseModel, Field

COMMENT_MARKER = "<!-- antigravity-sast-review -->"
MAX_DIFF_CHARS = 120_000
SEVERITY_ORDER = ("critical", "high", "medium", "low", "info")
SEVERITY_RANK = {sev: idx for idx, sev in enumerate(SEVERITY_ORDER)}
SEVERITY_ICON = {
    "critical": "CRITICAL",
    "high": "HIGH",
    "medium": "MEDIUM",
    "low": "LOW",
    "info": "INFO",
}

Severity = Literal["critical", "high", "medium", "low", "info"]


class SastFinding(BaseModel):
    severity: Severity = Field(description="Risk severity of the finding.")
    title: str = Field(description="Short title summarizing the vulnerability.")
    file: str = Field(description="Repository-relative file path.")
    line: int | None = Field(
        default=None,
        description="Line number in the new version of the file, if applicable.",
    )
    cwe: str | None = Field(
        default=None,
        description="Relevant CWE identifier (e.g., CWE-79, CWE-22), if applicable.",
    )
    description: str = Field(
        description="Concise explanation of the issue and its realistic impact."
    )
    recommendation: str = Field(
        description="Concrete, minimal fix or mitigation recommendation."
    )


class SastReport(BaseModel):
    summary: str = Field(
        description="Brief 1-3 sentence security summary of the pull request changes."
    )
    findings: list[SastFinding] = Field(
        default_factory=list,
        description="Security findings introduced or exposed by the pull request.",
    )


SYSTEM_INSTRUCTIONS = """\
You are an application security engineer performing a static application \
security testing (SAST) review of a pull request for Folio (a local-first \
Tauri v2 desktop app with a Rust backend in `src-tauri/` and a React/TypeScript \
frontend in `src/`).

Review ONLY real security issues introduced or materially worsened by the PR \
diff. Use your read-only file tools (`view_file`, `search_directory`, \
`list_directory`, `find_file`) to inspect surrounding code whenever you need \
context to confirm or rule out a finding.

Focus especially on:
- Rust / Tauri (`src-tauri/`):
  - SQL injection or unsafe query construction (`rusqlite`).
  - Path traversal / Zip Slip in archive extraction (`zip`, `tar`, `bzip2`) or \
file read/write/export paths.
  - SSRF or unvalidated outbound URLs (`reqwest`, `.ics` subscriptions, custom \
AI provider endpoints).
  - Cryptography and secret-storage misuse (`chacha20poly1305`, `argon2`, \
`getrandom`, `sha2`, `keyring`), weak nonces/salts, hardcoded secrets.
  - Overly permissive Tauri capabilities, command authorization, or asset \
protocol scope (`tauri.conf.json`, `capabilities/`).
  - Unsafe blocks, unhandled untrusted input panics leading to DoS, and \
logging sensitive meeting transcripts or API keys.
- TypeScript / React (`src/`):
  - XSS (`dangerouslySetInnerHTML`, unsafe `react-markdown` / link handling).
  - Unsafe `javascript:` / external URL handling.
  - Secrets or tokens exposed in frontend bundles or logs.
- CI / Build (`.github/`, `scripts/`):
  - GitHub Actions script injection (untrusted `${{ ... }}` in `run:`), \
overly broad token permissions, or secret exposure.

Avoid noise: do NOT report pure style nits, theoretical issues with no \
realistic attack path, or pre-existing unrelated code untouched by the PR. If \
no security issues are found, return an empty `findings` list and a concise \
summary.
"""


def read_diff(diff_file: Path | None) -> tuple[str, bool]:
    if diff_file is not None:
        text = diff_file.read_text(encoding="utf-8", errors="replace")
    else:
        text = sys.stdin.read()

    if len(text) > MAX_DIFF_CHARS:
        return text[:MAX_DIFF_CHARS], True
    return text, False


def build_prompt(
    diff: str,
    truncated: bool,
    pr_title: str,
    pr_body: str,
) -> str:
    parts = [
        "Perform a focused SAST review of the following pull request diff.",
    ]
    if pr_title:
        parts.append(f"\n## PR Title\n{pr_title}")
    if pr_body:
        trimmed_body = pr_body[:4000]
        parts.append(f"\n## PR Description\n{trimmed_body}")
    if truncated:
        parts.append(
            f"\n> Note: The diff exceeded {MAX_DIFF_CHARS:,} characters and was "
            "truncated. Inspect modified files directly if needed."
        )
    parts.append(f"\n## Git Diff\n```diff\n{diff}\n```")
    return "\n".join(parts)


def render_markdown(report: SastReport, truncated: bool = False) -> str:
    findings = sorted(
        report.findings,
        key=lambda f: SEVERITY_RANK.get(f.severity, len(SEVERITY_ORDER)),
    )

    lines = [
        COMMENT_MARKER,
        "## Antigravity SAST Security Review",
        "",
        report.summary.strip(),
        "",
    ]

    if truncated:
        lines.extend(
            [
                f"> **Note:** Diff exceeded {MAX_DIFF_CHARS:,} characters and "
                "was truncated for review.",
                "",
            ]
        )

    if not findings:
        lines.append("No security issues identified in this PR diff.")
    else:
        counts: dict[str, int] = {}
        for f in findings:
            counts[f.severity] = counts.get(f.severity, 0) + 1
        badge_parts = [
            f"**{counts[s]}** {s}" for s in SEVERITY_ORDER if counts.get(s)
        ]
        lines.append("Findings: " + " | ".join(badge_parts))
        lines.append("")

        for idx, f in enumerate(findings, start=1):
            location = f"`{f.file}`" + (f":{f.line}" if f.line else "")
            cwe_tag = f" ({f.cwe})" if f.cwe else ""
            sev_label = SEVERITY_ICON.get(f.severity, f.severity.upper())
            lines.extend(
                [
                    f"### {idx}. [{sev_label}] {f.title}{cwe_tag}",
                    f"- **Location:** {location}",
                    f"- **Issue:** {f.description.strip()}",
                    f"- **Recommendation:** {f.recommendation.strip()}",
                    "",
                ]
            )

    lines.append(
        "<sub>Automated AI-assisted SAST review powered by the Google "
        "Antigravity SDK (read-only). Please verify findings before acting.</sub>"
    )
    return "\n".join(lines).rstrip() + "\n"


def meets_fail_threshold(findings: list[SastFinding], fail_on: str) -> bool:
    if fail_on == "none":
        return False
    threshold = SEVERITY_RANK[fail_on]
    return any(SEVERITY_RANK.get(f.severity, 99) <= threshold for f in findings)


async def run_review(
    workspace: str,
    prompt: str,
    max_model_calls: int,
    max_tool_calls: int,
) -> SastReport:
    # Strict read-only policy: deny everything except read/search/finish tools.
    policies = [
        policy.deny_all(),
        policy.allow("view_file"),
        policy.allow("list_directory"),
        policy.allow("search_directory"),
        policy.allow("find_file"),
        policy.allow("finish"),
    ]

    config = LocalAgentConfig(
        system_instructions=SYSTEM_INSTRUCTIONS,
        workspaces=[workspace],
        policies=policies,
        response_schema=SastReport,
        budget_config=types.BudgetConfig(
            max_model_calls=max_model_calls,
            max_tool_calls=max_tool_calls,
        ),
    )

    async with Agent(config) as agent:
        response = await agent.chat(prompt)
        raw = await response.structured_output()

    if not raw:
        raise RuntimeError(
            "Antigravity agent did not return structured SAST output."
        )

    return SastReport.model_validate(raw)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run read-only SAST review on a PR diff using Antigravity SDK."
    )
    parser.add_argument(
        "--diff-file",
        type=Path,
        default=None,
        help="Path to the git diff file. Reads from stdin if omitted.",
    )
    parser.add_argument(
        "--workspace",
        type=Path,
        default=Path.cwd(),
        help="Repository workspace root (default: current directory).",
    )
    parser.add_argument(
        "--output-md",
        type=Path,
        default=Path("sast-report.md"),
        help="Path to write the Markdown PR comment report.",
    )
    parser.add_argument(
        "--output-json",
        type=Path,
        default=Path("sast-report.json"),
        help="Path to write the structured JSON report.",
    )
    parser.add_argument(
        "--fail-on",
        choices=("none", *SEVERITY_ORDER),
        default=os.environ.get("SAST_FAIL_ON", "none").lower(),
        help="Fail with exit code 1 if any finding is at or above this severity.",
    )
    parser.add_argument(
        "--max-model-calls",
        type=int,
        default=15,
        help="Maximum model calls per PR review (default: 15).",
    )
    parser.add_argument(
        "--max-tool-calls",
        type=int,
        default=30,
        help="Maximum read-only tool calls per PR review (default: 30).",
    )
    return parser.parse_args()


def main() -> int:
    args = parse_args()

    if not os.environ.get("GEMINI_API_KEY"):
        print(
            "GEMINI_API_KEY is not set; cannot run Antigravity SAST review.",
            file=sys.stderr,
        )
        return 2

    diff, truncated = read_diff(args.diff_file)
    if not diff.strip():
        report = SastReport(
            summary="No code changes detected in the diff.",
            findings=[],
        )
    else:
        prompt = build_prompt(
            diff=diff,
            truncated=truncated,
            pr_title=os.environ.get("PR_TITLE", ""),
            pr_body=os.environ.get("PR_BODY", ""),
        )
        report = asyncio.run(
            run_review(
                workspace=str(args.workspace.resolve()),
                prompt=prompt,
                max_model_calls=args.max_model_calls,
                max_tool_calls=args.max_tool_calls,
            )
        )

    args.output_json.write_text(
        json.dumps(report.model_dump(), indent=2) + "\n",
        encoding="utf-8",
    )
    markdown = render_markdown(report, truncated=truncated)
    args.output_md.write_text(markdown, encoding="utf-8")

    print(f"SAST review complete: {len(report.findings)} finding(s).")
    if meets_fail_threshold(report.findings, args.fail_on):
        print(
            f"Failing check because at least one finding meets threshold '{args.fail_on}'.",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
