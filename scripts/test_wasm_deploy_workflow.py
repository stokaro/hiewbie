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

    def test_untrusted_build_cannot_read_deployment_credentials(self) -> None:
        preview_package = self.workflow.split("  preview-package:", 1)[1].split("  preview-deploy:", 1)[0]
        self.assertIn("without deployment credentials", preview_package)
        self.assertNotIn("secrets.", preview_package)
        self.assertIn("persist-credentials: false", preview_package)
        self.assertIn("npm run check:online", preview_package)

    def test_deployments_recheck_before_credentials_are_exposed(self) -> None:
        preview_deploy = self.workflow.split("  preview-deploy:", 1)[1].split("  production:", 1)[0]
        production = self.workflow.split("  production:", 1)[1].split("  reject-non-main:", 1)[0]
        self.assertLess(preview_deploy.index("npm run check:online"), preview_deploy.index("secrets.CLOUDFLARE_API_TOKEN"))
        self.assertLess(production.index("npm run check:online"), production.index("secrets.CLOUDFLARE_API_TOKEN"))
        for job in (preview_deploy, production):
            self.assertIn("secrets.CLOUDFLARE_ACCOUNT_ID", job)
            self.assertIn("secrets.CLOUDFLARE_API_TOKEN", job)


if __name__ == "__main__":
    unittest.main()
