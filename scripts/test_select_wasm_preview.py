#!/usr/bin/env python3
"""Unit tests for the privileged WASM preview selector."""

import io
import json
import os
import tempfile
import unittest
import urllib.request
from pathlib import Path
from unittest import mock

import select_wasm_preview


REPOSITORY = "stokaro/hiewbie"
COMMIT = "a" * 40


def pull_request(**changes: object) -> dict[str, object]:
    pull: dict[str, object] = {
        "state": "open",
        "base": {"ref": "main"},
        "head": {
            "ref": "feature/browser-save",
            "sha": COMMIT,
            "repo": {"full_name": REPOSITORY},
        },
        "labels": [{"name": "wasm-deploy"}],
    }
    pull.update(changes)
    return pull


class Response:
    def __init__(self, payload: object) -> None:
        self.payload = payload

    def __enter__(self) -> io.BytesIO:
        return io.BytesIO(json.dumps(self.payload).encode())

    def __exit__(self, *unused: object) -> None:
        return None


class SelectWasmPreviewTests(unittest.TestCase):
    def test_accepts_only_the_exact_tested_labeled_head(self) -> None:
        selected = select_wasm_preview.select_preview(
            pull_request(),
            repository=REPOSITORY,
            tested_commit=COMMIT,
            browser_gate_succeeded=True,
        )

        self.assertTrue(selected.eligible)
        self.assertEqual(selected.branch, "feature/browser-save")
        self.assertEqual(selected.commit, COMMIT)

    def test_skips_an_unlabeled_or_stale_head(self) -> None:
        unlabeled = pull_request(labels=[])
        stale = pull_request()
        assert isinstance(stale["head"], dict)
        stale["head"] = {**stale["head"], "sha": "b" * 40}

        self.assertFalse(
            select_wasm_preview.select_preview(
                unlabeled,
                repository=REPOSITORY,
                tested_commit=COMMIT,
                browser_gate_succeeded=True,
            ).eligible
        )
        self.assertFalse(
            select_wasm_preview.select_preview(
                stale,
                repository=REPOSITORY,
                tested_commit=COMMIT,
                browser_gate_succeeded=True,
            ).eligible
        )

    def test_skips_forks_non_main_and_closed_pull_requests(self) -> None:
        fork = pull_request()
        assert isinstance(fork["head"], dict)
        fork["head"] = {**fork["head"], "repo": {"full_name": "other/hiewbie"}}
        non_main = pull_request(base={"ref": "release"})
        closed = pull_request(state="closed")

        for pull in (fork, non_main, closed):
            with self.subTest(pull=pull):
                self.assertFalse(
                    select_wasm_preview.select_preview(
                        pull,
                        repository=REPOSITORY,
                        tested_commit=COMMIT,
                        browser_gate_succeeded=True,
                    ).eligible
                )

    def test_skips_a_successful_workflow_with_a_skipped_browser_job(self) -> None:
        selected = select_wasm_preview.select_preview(
            pull_request(),
            repository=REPOSITORY,
            tested_commit=COMMIT,
            browser_gate_succeeded=False,
        )

        self.assertFalse(selected.eligible)
        self.assertIn("did not succeed", selected.reason)

    @mock.patch.object(urllib.request, "urlopen")
    def test_main_fetches_the_pr_and_writes_sanitized_outputs(
        self, urlopen: mock.Mock
    ) -> None:
        urlopen.side_effect = [
            Response(
                {
                    "jobs": [
                        {
                            "name": "Packaged editor in Chromium",
                            "conclusion": "success",
                        }
                    ]
                }
            ),
            Response(pull_request()),
        ]
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "outputs"
            environment = {
                "GITHUB_OUTPUT": str(output),
                "GITHUB_TOKEN": "token",
                "HIEWBIE_BROWSER_RUN_ID": "47730012339",
                "HIEWBIE_PR_NUMBER": "300",
                "HIEWBIE_REPOSITORY": REPOSITORY,
                "HIEWBIE_TESTED_COMMIT": COMMIT,
            }
            with mock.patch.dict(os.environ, environment, clear=True):
                self.assertEqual(select_wasm_preview.main(), 0)
            values = dict(line.split("=", 1) for line in output.read_text().splitlines())

        self.assertEqual(values["eligible"], "true")
        self.assertEqual(values["branch"], "feature/browser-save")
        self.assertEqual(values["commit"], COMMIT)
        gate_request = urlopen.call_args_list[0].args[0]
        self.assertEqual(
            gate_request.full_url,
            "https://api.github.com/repos/stokaro/hiewbie/actions/runs/"
            "47730012339/jobs?filter=latest",
        )
        request = urlopen.call_args_list[1].args[0]
        self.assertEqual(
            request.full_url,
            "https://api.github.com/repos/stokaro/hiewbie/pulls/300",
        )
        self.assertEqual(request.headers["Authorization"], "Bearer token")


if __name__ == "__main__":
    unittest.main()
