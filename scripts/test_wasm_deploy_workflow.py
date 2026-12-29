#!/usr/bin/env python3
"""Protect the label-gated preview and verified production deployment contract."""

import pathlib
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]
WORKFLOW = ROOT / ".github" / "workflows" / "wasm-deploy.yml"
WEB_WORKFLOW = ROOT / ".github" / "workflows" / "web.yml"


class WasmDeployWorkflowTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.workflow = WORKFLOW.read_text()
        cls.web_workflow = WEB_WORKFLOW.read_text()

    def test_production_accepts_trusted_documentation_and_verified_releases(self) -> None:
        trigger_block = self.workflow.split("permissions:", 1)[0]
        self.assertIn("workflow_dispatch:", trigger_block)
        self.assertNotIn("\n  push:", trigger_block)
        self.assertIn("github.ref == 'refs/heads/main'", self.workflow)
        self.assertIn("github.ref != 'refs/heads/main'", self.workflow)
        production = self.workflow.split("  production:\n", 1)[1].split("  reject-non-main:\n", 1)[0]
        for required in (
            "github.event.workflow_run.head_repository.full_name == github.repository",
            "github.event.workflow_run.event == 'push'",
            "github.event.workflow_run.conclusion == 'success'",
            "github.event.workflow_run.name == 'Documentation site' && github.event.workflow_run.head_branch == 'main'",
            "github.event.workflow_run.name == 'Release candidate'",
            "Verify public GitHub release downloads",
            "gh release view",
            "ref: refs/heads/main",
            "check-publication.mjs dist/online/docs/build-info.json",
        ):
            self.assertIn(required, production)

    def test_preview_follows_the_unprivileged_browser_gate(self) -> None:
        self.assertIn("workflow_run:", self.workflow)
        self.assertIn("workflows: [Browser editor, Documentation site, Release candidate]", self.workflow)
        self.assertIn("github.event.workflow_run.name == 'Browser editor'", self.workflow)
        self.assertIn("types: [completed]", self.workflow)
        self.assertNotIn("pull_request_target:", self.workflow)
        self.assertIn("github.event.workflow_run.event == 'pull_request'", self.workflow)
        self.assertIn("github.event.workflow_run.conclusion == 'success'", self.workflow)
        self.assertIn("scripts/select_wasm_preview.py", self.workflow)

    def test_preview_and_production_do_not_share_workflow_concurrency(self) -> None:
        header, jobs = self.workflow.split("\njobs:\n", 1)
        preview, jobs = jobs.split("  production:\n", 1)
        production, rejected = jobs.split("  reject-non-main:\n", 1)
        self.assertNotIn("\nconcurrency:", header)
        self.assertIn(
            "    concurrency:\n"
            "      group: wasm-deploy-preview-${{ github.event.workflow_run.pull_requests[0].number }}\n"
            "      cancel-in-progress: true\n",
            preview,
        )
        self.assertIn(
            "    concurrency:\n"
            "      group: wasm-deploy-production\n"
            "      cancel-in-progress: false\n",
            production,
        )
        self.assertNotIn("    concurrency:", rejected)

    def test_wasm_label_requests_a_fresh_unprivileged_browser_gate(self) -> None:
        self.assertIn(
            "types: [opened, synchronize, reopened, labeled]", self.web_workflow
        )
        self.assertIn(
            "if: github.event.action != 'labeled' || "
            "github.event.label.name == 'wasm-deploy'",
            self.web_workflow,
        )

    def test_browser_gate_cancels_only_a_superseded_pull_request(self) -> None:
        self.assertIn("concurrency:", self.web_workflow)
        self.assertIn(
            "group: browser-editor-${{ github.event.pull_request.number || github.ref }}",
            self.web_workflow,
        )
        # A push to main waits for the one before it. The nightly build needs its checks.
        self.assertIn("cancel-in-progress: ${{ github.event_name != 'push' }}", self.web_workflow)

    def test_minimum_browser_has_explicit_runner_sandbox_disposition(self) -> None:
        current = self.web_workflow.split(
            "      - name: Qualify the candidate on the runner browser", 1
        )[1].split("      - name: Install the declared minimum Chrome", 1)[0]
        minimum = self.web_workflow.split(
            "      - name: Qualify the same candidate on Chrome 120", 1
        )[1].split("      - name: Verify the online hosting package", 1)[0]
        retained = self.web_workflow.split(
            "      - name: Retain the tested archive and browser qualification", 1
        )[1]
        self.assertNotIn("--disable-browser-sandbox", current)
        self.assertIn("--disable-browser-sandbox", minimum)
        self.assertIn("if: always()", retained)

    def test_preview_never_executes_or_transfers_untrusted_code(self) -> None:
        preview = self.workflow.split("  preview:", 1)[1].split("  production:", 1)[0]
        self.assertIn("ref: ${{ github.event.repository.default_branch }}", preview)
        self.assertNotIn("actions/upload-artifact", preview)
        self.assertNotIn("actions/download-artifact", preview)
        self.assertNotIn("npm ", preview)
        self.assertNotIn("github.event.pull_request.head", preview)
        self.assertIn("scripts/trigger_cloudflare_build.py", preview)
        self.assertIn("secrets.CLOUDFLARE_PREVIEW_TRIGGER_ID", preview)
        self.assertIn("if: steps.preview.outputs.eligible == 'true'", preview)

    def test_preview_resolves_the_exact_tested_head_without_cloudflare_secrets(self) -> None:
        preview = self.workflow.split("  preview:", 1)[1].split("  production:", 1)[0]
        select = preview.split("      - name: Select a tested labeled preview", 1)[1].split(
            "      - name: Trigger the isolated Cloudflare preview build", 1
        )[0]
        self.assertIn("HIEWBIE_PR_NUMBER", select)
        self.assertIn("HIEWBIE_BROWSER_RUN_ID", select)
        self.assertIn("github.event.workflow_run.head_sha", select)
        self.assertIn("GITHUB_TOKEN", select)
        self.assertNotIn("CLOUDFLARE_", select)

    def test_production_checks_before_triggering_cloudflare(self) -> None:
        production = self.workflow.split("  production:", 1)[1].split("  reject-non-main:", 1)[0]
        preflight = production.index("Require production deployment credentials")
        setup = production.index("actions/setup-node")
        checks = production.index("npm run check:online")
        trigger = production.index("Trigger the verified production build")
        self.assertLess(preflight, setup)
        self.assertLess(checks, trigger)
        self.assertIn("--check-environment", production[preflight:setup])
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
