#!/usr/bin/env python3
"""Unit tests for the credential-isolated Workers Builds trigger client."""

import io
import json
import os
import unittest
import urllib.request
from unittest import mock

import trigger_cloudflare_build


class Response:
    def __init__(self, payload: object) -> None:
        self.payload = payload

    def __enter__(self) -> io.BytesIO:
        return io.BytesIO(json.dumps(self.payload).encode())

    def __exit__(self, *unused: object) -> None:
        return None


class TriggerCloudflareBuildTests(unittest.TestCase):
    @mock.patch.dict(
        os.environ,
        {
            "CLOUDFLARE_ACCOUNT_ID": "account/with separator",
            "CLOUDFLARE_API_TOKEN": "secret-token",
            "CLOUDFLARE_BUILD_TRIGGER_ID": "trigger id",
        },
        clear=True,
    )
    @mock.patch.object(urllib.request, "urlopen")
    def test_posts_exact_branch_and_commit_without_exposing_token(self, urlopen: mock.Mock) -> None:
        urlopen.return_value = Response(
            {"success": True, "result": {"build_uuid": "build-123"}}
        )
        commit = "a" * 40

        build = trigger_cloudflare_build.trigger_build("feature/preview", commit)

        self.assertEqual(build, "build-123")
        request = urlopen.call_args.args[0]
        self.assertEqual(
            request.full_url,
            "https://api.cloudflare.com/client/v4/accounts/"
            "account%2Fwith%20separator/builds/triggers/trigger%20id/builds",
        )
        self.assertEqual(
            json.loads(request.data),
            {"branch": "feature/preview", "commit_hash": commit},
        )
        self.assertEqual(request.headers["Authorization"], "Bearer secret-token")

    def test_rejects_invalid_target_before_reading_credentials(self) -> None:
        with mock.patch.dict(os.environ, {}, clear=True):
            with self.assertRaisesRegex(ValueError, "commit must be"):
                trigger_cloudflare_build.trigger_build("main", "not-a-commit")

    def test_requires_every_credential(self) -> None:
        with mock.patch.dict(
            os.environ,
            {
                "CLOUDFLARE_ACCOUNT_ID": "account",
                "CLOUDFLARE_API_TOKEN": "token",
            },
            clear=True,
        ):
            with self.assertRaisesRegex(ValueError, "CLOUDFLARE_BUILD_TRIGGER_ID"):
                trigger_cloudflare_build.trigger_build("main", "b" * 40)

    @mock.patch.dict(
        os.environ,
        {
            "CLOUDFLARE_ACCOUNT_ID": "account",
            "CLOUDFLARE_API_TOKEN": "token",
            "CLOUDFLARE_BUILD_TRIGGER_ID": "trigger",
        },
        clear=True,
    )
    @mock.patch.object(urllib.request, "urlopen")
    def test_environment_check_never_contacts_cloudflare(self, urlopen: mock.Mock) -> None:
        with mock.patch(
            "sys.argv",
            [
                "trigger_cloudflare_build.py",
                "--branch",
                "main",
                "--commit",
                "d" * 40,
                "--check-environment",
            ],
        ):
            self.assertEqual(trigger_cloudflare_build.main(), 0)
        urlopen.assert_not_called()

    @mock.patch.dict(
        os.environ,
        {
            "CLOUDFLARE_ACCOUNT_ID": "account",
            "CLOUDFLARE_API_TOKEN": "token",
            "CLOUDFLARE_BUILD_TRIGGER_ID": "trigger",
        },
        clear=True,
    )
    @mock.patch.object(urllib.request, "urlopen")
    def test_requires_a_successful_build_identifier(self, urlopen: mock.Mock) -> None:
        urlopen.return_value = Response({"success": True, "result": {}})
        with self.assertRaisesRegex(RuntimeError, "omitted build_uuid"):
            trigger_cloudflare_build.trigger_build("main", "c" * 40)


if __name__ == "__main__":
    unittest.main()
