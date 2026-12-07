#!/usr/bin/env python3
"""Protect the label-gated preview and manual production deployment contract."""

import pathlib
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github" / "workflows" / "wasm-deploy.yml"


class WasmDeployWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.workflow = WORKFLOW.read_text()

    def test_production_has_no_automatic_trigger(self) -> None:
        trigger_block = self.workflow.split("permissions:", 1)[0]
        self.assertIn("workflow_dispatch:", trigger_block)
        self.assertNotIn("\n  push:", trigger_block)
        self.assertIn("github.ref == 'refs/heads/main'", self.workflow)
        self.assertIn("github.ref != 'refs/heads/main'", self.workflow)

    def test_preview_requires_the_label_and_same_repository(self) -> None:
        self.assertIn("pull_request_target:", self.workflow)
        self.assertIn("types: [labeled, synchronize, reopened]", self.workflow)
        self.assertIn("github.event.pull_request.base.ref == 'main'", self.workflow)
        self.assertIn("contains(github.event.pull_request.labels.*.name, 'wasm-deploy')", self.workflow)
        self.assertIn("github.event.label.name == 'wasm-deploy'", self.workflow)
        self.assertIn("github.event.pull_request.head.repo.full_name == github.repository", self.workflow)

    def test_preview_never_executes_or_transfers_untrusted_code(self) -> None:
        preview = self.workflow.split("  preview:", 1)[1].split("  production:", 1)[0]
        self.assertIn("ref: ${{ github.event.pull_request.base.sha }}", preview)
        self.assertNotIn("actions/upload-artifact", preview)
        self.assertNotIn("actions/download-artifact", preview)
        self.assertNotIn("npm ", preview)
        self.assertNotIn("ref: ${{ github.event.pull_request.head.sha }}", preview)
        self.assertIn("scripts/trigger_cloudflare_build.py", preview)
        self.assertIn("secrets.CLOUDFLARE_PREVIEW_TRIGGER_ID", preview)

    def test_production_checks_before_triggering_cloudflare(self) -> None:
        production = self.workflow.split("  production:", 1)[1].split("  reject-non-main:", 1)[0]
        self.assertLess(production.index("npm run check:online"), production.index("secrets.CLOUDFLARE_API_TOKEN"))
        self.assertIn("scripts/trigger_cloudflare_build.py", production)
        self.assertIn("secrets.CLOUDFLARE_PRODUCTION_TRIGGER_ID", production)

    def test_trigger_ids_are_not_interpolated_into_shell_source(self) -> None:
        self.assertIn(
            "CLOUDFLARE_BUILD_TRIGGER_ID: ${{ secrets.CLOUDFLARE_PREVIEW_TRIGGER_ID }}",
            self.workflow,
        )
        self.assertIn(
            "CLOUDFLARE_BUILD_TRIGGER_ID: ${{ secrets.CLOUDFLARE_PRODUCTION_TRIGGER_ID }}",
            self.workflow,
        )
        self.assertNotIn("--trigger ${{", self.workflow)


if __name__ == "__main__":
    unittest.main()
